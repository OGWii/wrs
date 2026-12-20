// Altered Rust port of libansnd. Copyright (c) 2025-2026 James Sawyer.
// See LICENSE.md and README.md for the original notice and credits.
#![no_std]
#![doc = include_str!("../README.md")]

#[cfg(all(not(test), not(target_arch = "powerpc")))]
compile_error!("ANSND targets Wii and GameCube PowerPC.");

#[cfg(target_arch = "powerpc")]
#[path = "dsp/runtime.rs"]
mod dsp_runtime;

#[path = "."]
mod pure {
    #![forbid(unsafe_code)]

    mod adpcm_offsets;
    pub mod dsp;
    mod voice_state;
    pub use voice_state::VoiceState;

    #[cfg(test)]
    pub(crate) mod tests;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Error {
        Full,
        InvalidId,
        Unallocated,
        Running,
        AlreadyLinked,
        NotLinked,
        NotConfigured,
        NotInitialized,
        InvalidBuffer,
        InvalidRate,
        InvalidVolume,
        Stalled,
        Retiring,
    }

    /// Return the original ANSND message for a numeric status code.
    ///
    /// This lookup does not require an initialized audio service. The numeric
    /// codes belong to the original ANSND API, not to the Rust [`Error`] enum.
    pub const fn error_message(code: i32) -> &'static str {
        match code {
            0 => "OK",
            -1 => "Library not initialized",
            -2 => "Invalid value(s) used to initialize a voice",
            -3 => "Invalid value input into a function",
            -4 => "Invalid samplerate used for voice initialization or resulting from pitch",
            -5 => "Invalid memory location given",
            -6 => "No available voices to allocate",
            -7 => "This voice id has not yet been allocated",
            -8 => "This voice has not been setup yet",
            -9 => "This voice has not been initialized yet",
            -10 => "This function cannot be called while the voice is running",
            -11 => "This voice is already linked to another and cannot be linked to a third",
            -12 => "This voice is not linked to another and cannot be unlinked",
            -13 => "The DSP has stalled, likely due to playing too many resampled voices at once",
            _ => "Unrecognized error code",
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Format {
        Mono8,
        Stereo8,
        Mono16Be,
        Stereo16Be,
        Adpcm,
    }

    /// A nonempty, complete logical sample region. Offsets use PCM frames or decoded ADPCM samples.
    /// ADPCM hardware reads can require additional resident backing.
    #[derive(Clone, Copy, Debug)]
    pub struct Samples<'a> {
        data: &'a [u8],
        logical_len: u32,
        format: Format,
        count: u32,
    }

    impl<'a> Samples<'a> {
        /// Borrow the logical data and retain a complete contiguous ADPCM guard if supplied.
        /// A missing guard does not prevent construction for logical data access.
        pub fn new(data: &'a [u8], format: Format, count: u32) -> Result<Self, Error> {
            use Format::*;
            let bytes = match format {
                Mono8 => Some(count),
                Stereo8 | Mono16Be => count.checked_mul(2),
                Stereo16Be => count.checked_mul(4),
                Adpcm => count.div_ceil(14).checked_mul(8),
            }
            .filter(|&n| n != 0)
            .ok_or(Error::InvalidBuffer)?;
            let logical = data.get(..bytes as usize).ok_or(Error::InvalidBuffer)?;
            let resident_len = Self::resident_len(bytes, format, count)?;
            let data = data.get(..resident_len).unwrap_or(logical);
            Ok(Self {
                data,
                logical_len: bytes,
                format,
                count,
            })
        }

        fn resident_len(logical_len: u32, format: Format, count: u32) -> Result<usize, Error> {
            let guard = if format == Format::Adpcm && count.is_multiple_of(14) {
                8
            } else {
                0
            };
            logical_len
                .checked_add(guard)
                .map(|len| len as usize)
                .ok_or(Error::InvalidBuffer)
        }

        /// Borrow only the logical sample bytes, without ADPCM guard data.
        pub fn bytes(&self) -> &'a [u8] {
            &self.data[..self.logical_len as usize]
        }

        /// Borrow the minimum contiguous span required for DSP playback.
        ///
        /// ADPCM with a decoded count divisible by 14 requires one complete
        /// initialized 8-byte guard block after the logical data. The guard
        /// does not increase the decoded count. Return [Error::InvalidBuffer]
        /// if the caller did not supply the full block to [Samples::new].
        ///
        /// Map and retain this span through DSP release. Flush it for Wii
        /// playback or copy it to GameCube ARAM. The caller must provide any
        /// additional padding required by its mapping or DMA alignment.
        pub fn resident_bytes(&self) -> Result<&'a [u8], Error> {
            let resident_len = Self::resident_len(self.logical_len, self.format, self.count)?;
            self.data.get(..resident_len).ok_or(Error::InvalidBuffer)
        }
        pub fn format(&self) -> Format {
            self.format
        }
    }

    #[derive(Clone, Copy, Debug)]
    pub struct Config<'a> {
        pub samples: Samples<'a>,
        pub start: u32,
        /// Half-open interval in decoded units.
        pub loop_region: Option<(u32, u32)>,
        pub rate: u32,
        pub pitch: f32,
        pub volume: [f32; 2],
    }

    fn check_volume(volume: [f32; 2]) -> Result<(), Error> {
        if volume.iter().all(|v| (-1.0..=1.0).contains(v)) {
            Ok(())
        } else {
            Err(Error::InvalidVolume)
        }
    }

    #[derive(Clone, Copy, Debug)]
    pub enum Output {
        Wii32,
        Wii48,
        GameCube32,
        GameCube48,
        GameCube96,
    }

    impl Output {
        fn frequency(self) -> f32 {
            let divisor = match self {
                Self::Wii32 => 1687.5,
                Self::Wii48 => 1125.0,
                Self::GameCube32 => 1686.0,
                Self::GameCube48 => 1124.0,
                Self::GameCube96 => 562.0,
            };
            54_000_000.0 / divisor
        }

        fn check_rate(self, rate: u32, pitch: f32) -> Result<(), Error> {
            let maximum = self.frequency() * 4.0;
            if (50.0..=maximum).contains(&(rate as f32 * pitch)) {
                Ok(())
            } else {
                Err(Error::InvalidRate)
            }
        }
    }

    #[derive(Clone, Copy, Debug, Default)]
    struct Voice<'a> {
        peer: Option<usize>,
        config: Option<Config<'a>>,
        running: bool,
        paused: bool,
        retiring: bool,
        initialized: bool,
        loop_exit_pending: bool,
        report_pending: bool,
        delay_us: u32,
        delay_start_pending: bool,
    }

    /// Pending controls owned by one audio service. IDs are valid only until deallocation.
    pub struct Voices<'a> {
        slots: [Option<Voice<'a>>; 48],
        output: Output,
    }

    impl<'a> Voices<'a> {
        pub fn new(output: Output) -> Self {
            Self {
                slots: [None; 48],
                output,
            }
        }

        /// Retarget the pending voice controls to another output rate on this console.
        ///
        /// Validate every configured slot, including paused, stopped and retiring
        /// voices, before changing the rate. Do not change sample pointers, loop
        /// settings or voice state. The next update of each released parameter
        /// block recomputes resampling controls without resetting DSP position.
        ///
        /// This does not change AI or DSP hardware. Coordinate any hardware rate
        /// change with the service owner before publishing the updated controls.
        pub fn retarget_output(&mut self, output: Output) -> Result<(), Error> {
            let is_wii = |output| matches!(output, Output::Wii32 | Output::Wii48);
            if is_wii(self.output) != is_wii(output) {
                return Err(Error::InvalidRate);
            }
            for voice in self.slots.iter().flatten() {
                if let Some(config) = voice.config {
                    output.check_rate(config.rate, config.pitch)?;
                }
            }
            self.output = output;
            Ok(())
        }

        pub fn allocate(&mut self) -> Result<usize, Error> {
            let id = self
                .slots
                .iter()
                .position(Option::is_none)
                .ok_or(Error::Full)?;
            self.slots[id] = Some(Voice::default());
            Ok(id)
        }

        fn voice(&self, id: usize) -> Result<Voice<'a>, Error> {
            let voice = self
                .slots
                .get(id)
                .ok_or(Error::InvalidId)?
                .ok_or(Error::Unallocated)?;
            if voice.retiring {
                return Err(Error::Retiring);
            }
            Ok(voice)
        }

        fn detach(&mut self, id: usize, mut voice: Voice<'a>) {
            if let Some(peer) = voice.peer.take()
                && let Some(other) = &mut self.slots[peer]
            {
                other.peer = None;
            }
            self.slots[id] = Some(voice);
        }

        pub fn deallocate(&mut self, id: usize) -> Result<(), Error> {
            let mut voice = self.voice(id)?;
            voice.retiring = true;
            self.detach(id, voice);
            Ok(())
        }

        /// Call after the consumer releases the samples and the ERASED callback returns.
        pub fn complete_erase(&mut self, id: usize) -> Result<(), Error> {
            self.complete_erase_after(id, || {})
        }

        fn complete_erase_after(&mut self, id: usize, report: impl FnOnce()) -> Result<(), Error> {
            let slot = self.slots.get_mut(id).ok_or(Error::InvalidId)?;
            if !slot.is_some_and(|v| v.retiring) {
                return Err(Error::InvalidId);
            }
            report();
            *slot = None;
            Ok(())
        }

        pub fn configure(&mut self, id: usize, config: Config<'a>) -> Result<(), Error> {
            self.configure_delayed(id, config, 0)
        }

        /// Delay the first playback after configuration by the specified microseconds.
        pub fn configure_delayed(
            &mut self,
            id: usize,
            config: Config<'a>,
            delay_us: u32,
        ) -> Result<(), Error> {
            let voice = self.voice(id)?;
            if voice.running {
                return Err(Error::Running);
            }
            self.output.check_rate(config.rate, config.pitch)?;
            check_volume(config.volume)?;
            let count = config.samples.count;
            if config.start >= count || config.loop_region.is_some_and(|(a, b)| a >= b || b > count)
            {
                return Err(Error::InvalidBuffer);
            }
            self.slots[id] = Some(Voice {
                peer: voice.peer,
                config: Some(config),
                report_pending: true,
                delay_us,
                ..Voice::default()
            });
            Ok(())
        }

        pub fn link(&mut self, a: usize, b: usize) -> Result<(), Error> {
            if a == b {
                return Err(Error::InvalidId);
            }
            let endpoint = |id| {
                let voice = self.voice(id)?;
                if voice.running {
                    return Err(Error::Running);
                }
                if voice.peer.is_some() {
                    return Err(Error::AlreadyLinked);
                }
                Ok(voice)
            };
            let mut left = endpoint(a)?;
            let mut right = endpoint(b)?;
            left.peer = Some(b);
            right.peer = Some(a);
            self.slots[a] = Some(left);
            self.slots[b] = Some(right);
            Ok(())
        }

        pub fn unlink(&mut self, id: usize) -> Result<(), Error> {
            let voice = self.voice(id)?;
            voice.config.ok_or(Error::NotConfigured)?;
            voice.peer.ok_or(Error::NotLinked)?;
            self.detach(id, voice);
            Ok(())
        }

        /// Stage both changes before publishing either one.
        fn update_pair(
            &mut self,
            id: usize,
            edit: impl Fn(&mut Voice<'a>) -> Result<(), Error>,
        ) -> Result<(), Error> {
            let prepare = |index| {
                let mut v = self.voice(index)?;
                v.config.ok_or(Error::NotConfigured)?;
                edit(&mut v)?;
                v.report_pending = true;
                Ok(v)
            };
            let first = prepare(id)?;
            if let Some(peer) = first.peer {
                let second = prepare(peer)?;
                self.slots[peer] = Some(second);
            }
            self.slots[id] = Some(first);
            Ok(())
        }

        pub fn start(&mut self, id: usize, stalled: bool) -> Result<(), Error> {
            if stalled {
                return Err(Error::Stalled);
            }
            self.update_pair(id, |v| {
                if !v.running && v.delay_us != 0 {
                    v.delay_start_pending = true;
                }
                v.running = true;
                v.paused = false;
                Ok(())
            })
        }

        pub fn stop(&mut self, id: usize) -> Result<(), Error> {
            self.update_pair(id, |v| {
                v.running = false;
                Ok(())
            })
        }

        /// Stop looping at the next released DSP parameter block. Continue from
        /// the existing sample position to the end of the resident allocation.
        /// Both members of a linked pair must have prepared a block.
        pub fn stop_looping(&mut self, id: usize) -> Result<(), Error> {
            self.update_pair(id, |voice| {
                if !voice.initialized {
                    return Err(Error::NotInitialized);
                }
                let config = voice.config.as_mut().ok_or(Error::NotConfigured)?;
                voice.loop_exit_pending |= config.loop_region.take().is_some();
                Ok(())
            })
        }

        pub fn set_paused(&mut self, id: usize, paused: bool, stalled: bool) -> Result<(), Error> {
            if !paused && stalled {
                return Err(Error::Stalled);
            }
            self.update_pair(id, |v| {
                v.paused = paused;
                Ok(())
            })
        }

        pub fn set_pitch(&mut self, id: usize, pitch: f32) -> Result<(), Error> {
            let output = self.output;
            self.update_pair(id, |v| {
                let config = v.config.as_mut().ok_or(Error::NotConfigured)?;
                output.check_rate(config.rate, pitch)?;
                config.pitch = pitch;
                Ok(())
            })
        }

        pub fn set_volume(&mut self, id: usize, volume: [f32; 2]) -> Result<(), Error> {
            let mut voice = self.voice(id)?;
            let config = voice.config.as_mut().ok_or(Error::NotConfigured)?;
            check_volume(volume)?;
            config.volume = volume;
            voice.report_pending = true;
            self.slots[id] = Some(voice);
            Ok(())
        }
    }
}

pub use pure::{Config, Error, Format, Output, Samples, VoiceState, Voices, dsp, error_message};

#[cfg(test)]
pub(crate) use pure::tests;
