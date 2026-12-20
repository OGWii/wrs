// Altered Rust port of libansnd. Copyright (c) 2025-2026 James Sawyer.
// See LICENSE.md and README.md for the original notice and credits.
//! DSP wire image preparation. No hardware access.

use super::{Error, Format, Output, Voices};

/// Physical address supplied by the owner of the mapped allocation.
/// ARAM bounds are the runtime base and exclusive limit.
#[derive(Clone, Copy)]
pub enum Location {
    Wii(u32),
    GameCube { address: u32, base: u32, limit: u32 },
}

impl Location {
    fn checked(self, output: Output, bytes: u32) -> Result<u32, Error> {
        use Output::*;
        let (address, base, limit) = match (output, self) {
            (Wii32 | Wii48, Self::Wii(a)) if a < 0x0180_0000 => (a, 0, 0x0180_0000),
            (Wii32 | Wii48, Self::Wii(a)) => (a, 0x1000_0000, 0x1400_0000),
            (
                GameCube32 | GameCube48 | GameCube96,
                Self::GameCube {
                    address,
                    base,
                    limit,
                },
            ) => (address, base, limit),
            _ => return Err(Error::InvalidBuffer),
        };
        if address == 0
            || address < base
            || address.checked_add(bytes).is_none_or(|end| end > limit)
        {
            return Err(Error::InvalidBuffer);
        }
        Ok(address)
    }
}

/// Aligned, big-endian image. Initial controls and codec fields for resident samples.
#[repr(C, align(32))]
#[derive(Debug)]
pub struct ParameterBlock([u8; 128]);

const _: () = assert!(size_of::<ParameterBlock>() == 128 && align_of::<ParameterBlock>() == 32);

impl ParameterBlock {
    fn word(&mut self, offset: usize, value: u16) {
        self.0[offset * 2..offset * 2 + 2].copy_from_slice(&value.to_be_bytes());
    }
    fn history(&mut self, offset: usize, state: History) {
        self.word(offset, state.predictor_scale);
        self.word(offset + 1, state.previous[0] as u16);
        self.word(offset + 2, state.previous[1] as u16);
    }
    fn address(&mut self, word: usize, value: u32) {
        self.0[word * 2..word * 2 + 4].copy_from_slice(&value.to_be_bytes());
    }
    pub fn bytes(&self) -> &[u8; 128] {
        &self.0
    }
}

const LOOPED: u16 = 4;
const BUFFER_BASE_WORD: usize = 0x2d;
const BUFFER_END_WORD: usize = 0x2f;

impl Voices<'_> {
    // Initialize only fresh voices. Live pitch changes must preserve the sample ring.
    fn initial_block(&self, id: usize) -> Result<(super::Config<'_>, ParameterBlock), Error> {
        let voice = self.voice(id)?;
        let cfg = voice.config.ok_or(Error::NotConfigured)?;
        let mut block = ParameterBlock([0; 128]);
        let [left, right] = cfg.volume;
        block.word(0x20, nearest_even(right * 32767.0) as i16 as u16);
        block.word(0x21, nearest_even(left * 32767.0) as i16 as u16);
        let frequency = self.output.frequency();
        let rate = cfg.rate as f32 * cfg.pitch;
        let unity = 1u32 << 16;
        let mut relative = nearest_even(unity as f32 * (rate / frequency)) as u32;
        if relative.abs_diff(unity) < 0x100 {
            relative = unity;
        }
        block.address(0x22, relative);
        let step = if relative > unity {
            nearest_even(32767.0 * (frequency / rate)) as u16
        } else {
            0x7fff
        };
        let size = nearest_even(131068.0 / f32::from(step)) as u16;
        block.word(0x27, 16 - size);
        block.word(0x28, size - 1);
        // PB_FILTER_STEP_512 is word 0x29 in dspmixer.s, before correction.
        block.word(0x29, (step >> 6) & 0x1fc);
        block.word(0x2a, step);
        let mut flags = 0x0800;
        if voice.running {
            flags |= 0x80;
        }
        if voice.paused {
            flags |= 0x20;
        }
        if cfg.loop_region.is_some() {
            flags |= LOOPED;
        }
        flags |= match cfg.samples.format {
            Format::Stereo8 | Format::Stereo16Be => 1,
            Format::Adpcm => 2,
            _ => 0,
        };
        block.word(0x26, flags);
        Ok((cfg, block))
    }

    /// Prepare a new image without changing the live voice. The caller must
    /// establish that the allocation at this location holds the configured data.
    pub fn pcm_addresses(&self, id: usize, location: Location) -> Result<ParameterBlock, Error> {
        let (cfg, mut block) = self.initial_block(id)?;
        let (base, width, channels) = cfg.samples.pcm_layout(self.output, location)?;
        let end = cfg.loop_region.map_or(cfg.samples.count, |(_, end)| end);
        if cfg.start >= end {
            return Err(Error::InvalidBuffer);
        }
        let (format, gain) = if width == 1 {
            (0x19, 0x100)
        } else {
            (0xa, 0x800)
        };
        block.word(0x2c, format);
        block.word(0x36, gain);
        block.address(BUFFER_BASE_WORD, base);
        block.address(BUFFER_END_WORD, base + end * channels - 1);
        block.address(0x31, base + cfg.start * channels);
        if let Some((start, _)) = cfg.loop_region {
            block.address(0x3b, base + start * channels);
        }
        Ok(block)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct History {
    pub predictor_scale: u16,
    /// Most recent sample first.
    pub previous: [i16; 2],
}

pub struct Adpcm {
    pub coefficients: [i16; 16],
    pub initial: History,
    pub loop_history: Option<History>,
    pub gain: u16,
}

/// Convert a zero-based decoded sample to a nibble, skipping each frame header.
fn nibble(sample: u32) -> Result<u32, Error> {
    (sample / 14)
        .checked_mul(16)
        .and_then(|n| n.checked_add(2 + sample % 14))
        .ok_or(Error::InvalidBuffer)
}

impl Voices<'_> {
    /// Prepare standard DSP ADPCM. Config offsets are decoded samples.
    /// The loop end is exclusive in Rust and inclusive on the accelerator.
    ///
    /// The supplied location must hold the complete [super::Samples::resident_bytes]
    /// span, including any required guard. Retain it through DSP release.
    /// Validate the full resident buffer even for a shorter loop, so exiting
    /// the loop can extend playback to its logical end.
    pub fn adpcm_addresses(
        &self,
        id: usize,
        location: Location,
        codec: &Adpcm,
    ) -> Result<ParameterBlock, Error> {
        let (cfg, mut block) = self.initial_block(id)?;
        if !matches!(cfg.samples.format, Format::Adpcm)
            || cfg.loop_region.is_some() != codec.loop_history.is_some()
        {
            return Err(Error::InvalidBuffer);
        }
        let (base, last) = cfg.samples.adpcm_layout(self.output, location)?;
        let at = |sample| {
            base.checked_add(nibble(sample)?)
                .ok_or(Error::InvalidBuffer)
        };

        block.address(BUFFER_BASE_WORD, base);
        block.address(0x31, at(cfg.start)?);
        block.history(0x33, codec.initial);
        block.word(0x36, codec.gain);
        for (i, &c) in codec.coefficients.iter().enumerate() {
            block.word(0x10 + i, c as u16);
        }
        if let (Some((start, end)), Some(history)) = (cfg.loop_region, codec.loop_history) {
            if cfg.start >= end {
                return Err(Error::InvalidBuffer);
            }
            block.address(BUFFER_END_WORD, at(end - 1)?);
            block.address(0x3b, at(start)?);
            block.history(0x3d, history);
        } else {
            block.address(BUFFER_END_WORD, last);
        }
        Ok(block)
    }
}

// Inputs are finite and bounded by the validated gain and rate limits.
// Match lrintf under the default rounding mode without a libm dependency.
fn nearest_even(value: f32) -> i32 {
    let integer = value as i32;
    let fraction = (value - integer as f32).abs();
    if fraction > 0.5 || (fraction == 0.5 && integer & 1 != 0) {
        integer + if value < 0.0 { -1 } else { 1 }
    } else {
        integer
    }
}

#[cfg(test)]
#[test]
fn rounding_matches_host_at_half_steps() {
    for n in -32767..=32767 {
        let value = n as f32 + 0.5;
        assert_eq!(nearest_even(value), value.round_ties_even() as i32);
    }
}

impl ParameterBlock {
    fn read_word(&self, offset: usize) -> u16 {
        u16::from_be_bytes([self.0[offset * 2], self.0[offset * 2 + 1]])
    }

    // The DSP saves the low four bits of AR1. The active ring ends at
    // slot 15. Its wrapping register holds the length minus one.
    fn resize_history(&mut self, size: usize, adpcm: bool) -> Result<(), Error> {
        let old = usize::from(self.read_word(0x28)) + 1;
        let cursor = usize::from(self.read_word(0x27));
        if !(4..=16).contains(&old) || !(16 - old..16).contains(&cursor) {
            return Err(Error::InvalidBuffer);
        }
        if old == size {
            return Ok(());
        }
        let keep = old.min(size);
        let start = 16 - old;
        let first = cursor - start + (old - keep);
        let channels = if adpcm { 1 } else { 2 };
        for channel in 0..channels {
            let offset = 32 * channel;
            let data = &mut self.0[offset..offset + 32];
            let mut samples = [0u8; 32];
            for i in 0..keep {
                let src = 2 * (start + (first + i) % old);
                let dst = 2 * (16 - keep + i);
                samples[dst..dst + 2].copy_from_slice(&data[src..src + 2]);
            }
            data.copy_from_slice(&samples);
        }
        self.word(0x27, (16 - size) as u16);
        self.word(0x28, (size - 1) as u16);
        Ok(())
    }
}

impl Voices<'_> {
    /// Apply pending gains and pitch to the same voice's resident image
    /// after the DSP releases it. Preserve phase, playback position and flags.
    pub fn update_mix(&self, id: usize, image: &mut ParameterBlock) -> Result<(), Error> {
        let (_, controls) = self.initial_block(id)?;
        let flags = image.read_word(0x26);
        // Reject unallocated images and inconsistent channel or codec layouts.
        if (flags ^ controls.read_word(0x26)) & 0x0803 != 0 {
            return Err(Error::InvalidBuffer);
        }
        image.resize_history(usize::from(controls.read_word(0x28)) + 1, flags & 2 != 0)?;
        for word in [0x20, 0x21, 0x22, 0x23, 0x29, 0x2a] {
            image.word(word, controls.read_word(word));
        }
        Ok(())
    }
}

impl Output {
    pub(crate) fn cycle_us(self) -> u32 {
        match self {
            Self::Wii32 | Self::GameCube32 => 7500,
            Self::Wii48 | Self::GameCube48 => 5000,
            Self::GameCube96 => 2500,
        }
    }
}

impl Voices<'_> {
    /// Call once per 240-frame output cycle after the DSP releases this image.
    /// Use a fresh image after start. A finished image stops its voice.
    /// Returns true when the DSP reported completion.
    pub fn prepare_cycle(&mut self, id: usize, image: &mut ParameterBlock) -> Result<bool, Error> {
        let mut voice = self.voice(id)?;
        let mut flags = image.read_word(0x26);
        let loop_end = if voice.loop_exit_pending && flags & LOOPED != 0 {
            let samples = voice.config.ok_or(Error::NotConfigured)?.samples;
            let base = (u32::from(image.read_word(BUFFER_BASE_WORD)) << 16)
                | u32::from(image.read_word(BUFFER_BASE_WORD + 1));
            Some(samples.full_end(base)?)
        } else {
            None
        };
        self.update_mix(id, image)?;
        if let Some(end) = loop_end {
            image.address(BUFFER_END_WORD, end);
            flags &= !LOOPED;
        }
        voice.loop_exit_pending = false;
        voice.initialized = true;
        let finished = flags & 0x40 != 0;
        if finished {
            voice.running = false;
        }
        flags &= !(0x80 | 0x40 | 0x20 | 0x10);
        if voice.paused {
            flags |= 0x20;
        }
        if voice.running {
            flags |= 0x80;
            let cycle = self.output.cycle_us();
            // The C path updates the delay in both initialization and the
            // first DSP request. A subcycle initialization just sets the tail.
            if voice.delay_start_pending {
                voice.delay_start_pending = false;
                if voice.delay_us >= cycle {
                    voice.delay_us -= cycle;
                }
            }
            if voice.delay_us >= cycle {
                flags |= 0x10;
                voice.delay_us -= cycle;
                image.word(0x25, 0);
            } else if voice.delay_us != 0 {
                let frames =
                    nearest_even(voice.delay_us as f32 * self.output.frequency() / 1_000_000.0);
                voice.delay_us = 0;
                // A nearly complete cycle can round to all 240 frames.
                if frames >= 240 {
                    flags |= 0x10;
                    image.word(0x25, 0);
                } else {
                    image.word(0x25, frames as u16);
                }
            }
        }
        image.word(0x26, flags);
        self.slots[id] = Some(voice);
        Ok(finished)
    }
}

mod stream;
pub use stream::{Chunk, Stream};

impl super::Samples<'_> {
    fn pcm_shape(self) -> Result<(u32, u32), Error> {
        match self.format {
            Format::Mono8 => Ok((1, 1)),
            Format::Stereo8 => Ok((1, 2)),
            Format::Mono16Be => Ok((2, 1)),
            Format::Stereo16Be => Ok((2, 2)),
            Format::Adpcm => Err(Error::InvalidBuffer),
        }
    }

    fn full_end(self, base: u32) -> Result<u32, Error> {
        let offset = if self.format == Format::Adpcm {
            nibble(self.count - 1)?
        } else {
            let (_, channels) = self.pcm_shape()?;
            self.count
                .checked_mul(channels)
                .ok_or(Error::InvalidBuffer)?
                - 1
        };
        base.checked_add(offset).ok_or(Error::InvalidBuffer)
    }

    fn pcm_layout(self, output: Output, location: Location) -> Result<(u32, u32, u32), Error> {
        let (width, channels) = self.pcm_shape()?;
        let address = location.checked(output, self.bytes().len() as u32)?;
        if address % width != 0 {
            return Err(Error::InvalidBuffer);
        }
        // The full byte span was checked above. DSP addresses count samples.
        let base = address / width;

        Ok((base, width, channels))
    }
    fn adpcm_layout(self, output: Output, location: Location) -> Result<(u32, u32), Error> {
        let bytes = self.resident_bytes()?.len() as u32;
        let address = location.checked(output, bytes)?;
        let base = address.checked_mul(2).ok_or(Error::InvalidBuffer)?;

        Ok((base, self.full_end(base)?))
    }
}
#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn wrapped_stereo_history_grows_then_shrinks() {
        let mut block = ParameterBlock([0; 128]);
        block.word(0x27, 14);
        block.word(0x28, 3);
        for i in 0..32 {
            block.word(i, i as u16);
        }
        block.resize_history(8, false).unwrap();
        for channel in [0, 16] {
            for (i, value) in [14, 15, 12, 13].into_iter().enumerate() {
                assert_eq!(block.read_word(channel + 12 + i), value + channel as u16);
            }
            assert_eq!(block.read_word(channel + 11), 0);
        }
        block.word(0x27, 10);
        block.resize_history(4, false).unwrap();
        assert_eq!([12, 13, 14, 15].map(|i| block.read_word(i)), [12, 13, 0, 0]);
    }

    #[test]
    fn coefficients_survive_resize_and_invalid_cursors_do_not_mutate() {
        let mut block = ParameterBlock([0xab; 128]);
        block.word(0x28, 3);
        block.word(0x27, 11);
        let before = block.0;
        assert_eq!(block.resize_history(8, true), Err(Error::InvalidBuffer));
        assert_eq!(block.0, before);
        block.word(0x27, 13);
        block.resize_history(16, true).unwrap();
        assert_eq!(&block.0[32..64], &[0xab; 32]);
    }

    #[test]
    fn every_ring_size_and_cursor_preserves_newest_samples() {
        for old in 4usize..=16 {
            for cursor in 16 - old..16 {
                for size in 4usize..=16 {
                    let mut image = ParameterBlock([0; 128]);
                    image.word(0x27, cursor as u16);
                    image.word(0x28, (old - 1) as u16);
                    let mut slot = cursor;
                    for age in 1..=old {
                        if slot == 16 - old {
                            slot = 16;
                        }
                        slot -= 1;
                        image.word(slot, age as u16);
                    }
                    let before = image.0;
                    image.resize_history(size, false).unwrap();
                    if size == old {
                        assert_eq!(image.0, before);
                        continue;
                    }
                    assert_eq!(image.read_word(0x27), (16 - size) as u16);
                    for age in 1..=16 {
                        let expected = if age <= old.min(size) { age as u16 } else { 0 };
                        assert_eq!(image.read_word(16 - age), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn finished_image_reports_once_and_stops() {
        let mut pool = Voices::new(Output::Wii48);
        pool.allocate().unwrap();
        pool.configure(0, crate::tests::config(48000)).unwrap();
        pool.start(0, false).unwrap();
        let mut image = pool.pcm_addresses(0, Location::Wii(0x4000)).unwrap();
        image.word(0x26, 0x08c0);
        assert!(pool.prepare_cycle(0, &mut image).unwrap());
        assert_eq!(image.read_word(0x26), 0x0800);
        assert!(!pool.voice(0).unwrap().running);
        assert!(!pool.prepare_cycle(0, &mut image).unwrap());
    }
}

pub mod task;

#[cfg(target_arch = "powerpc")]
pub mod runtime {
    pub use crate::dsp_runtime::*;
}

#[cfg(test)]
mod loop_exit_tests {
    use super::*;
    use crate::{Config, Samples};

    fn config(format: Format, bytes: &'static [u8], count: u32) -> Config<'static> {
        Config {
            samples: Samples::new(bytes, format, count).unwrap(),
            start: 0,
            loop_region: Some((1, 3)),
            rate: 48_000,
            pitch: 1.0,
            volume: [0.5; 2],
        }
    }

    fn address(image: &ParameterBlock, word: usize) -> u32 {
        (u32::from(image.read_word(word)) << 16) | u32::from(image.read_word(word + 1))
    }

    #[test]
    fn linked_pcm_waits_for_both_then_extends_each_resident_end() {
        let mut voices = Voices::new(Output::Wii48);
        assert_eq!(voices.stop_looping(0), Err(Error::Unallocated));
        for (id, cfg) in [
            config(Format::Stereo16Be, &[0; 32], 8),
            config(Format::Mono8, &[0; 8], 8),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(voices.allocate(), Ok(id));
            assert_eq!(voices.stop_looping(id), Err(Error::NotConfigured));
            voices.configure(id, cfg).unwrap();
        }
        voices.link(0, 1).unwrap();
        voices.start(0, false).unwrap();
        let mut a = voices.pcm_addresses(0, Location::Wii(0x4000)).unwrap();
        let mut b = voices.pcm_addresses(1, Location::Wii(0x5000)).unwrap();
        assert_eq!(voices.stop_looping(0), Err(Error::NotInitialized));
        voices.prepare_cycle(0, &mut a).unwrap();
        assert_eq!(voices.stop_looping(0), Err(Error::NotInitialized));
        assert_eq!(
            voices.voice(0).unwrap().config.unwrap().loop_region,
            Some((1, 3))
        );
        voices.prepare_cycle(1, &mut b).unwrap();
        a.address(0x31, 0x2004);
        b.address(0x31, 0x5002);
        assert_eq!(address(&a, BUFFER_END_WORD), 0x2005);
        assert_eq!(address(&b, BUFFER_END_WORD), 0x5002);
        voices.stop_looping(0).unwrap();
        assert!(a.read_word(0x26) & LOOPED != 0);
        voices.prepare_cycle(0, &mut a).unwrap();
        voices.prepare_cycle(1, &mut b).unwrap();
        assert_eq!(a.read_word(0x26) & (LOOPED | 0x80), 0x80);
        assert_eq!(b.read_word(0x26) & (LOOPED | 0x80), 0x80);
        assert_eq!(address(&a, BUFFER_END_WORD), 0x200f);
        assert_eq!(address(&b, BUFFER_END_WORD), 0x5007);
        assert_eq!(address(&a, 0x31), 0x2004);
        assert_eq!(address(&b, 0x31), 0x5002);
    }

    #[test]
    fn adpcm_extends_to_real_last_nibble_without_resetting_decoder() {
        let mut voices = Voices::new(Output::Wii48);
        voices.allocate().unwrap();
        voices
            .configure(0, config(Format::Adpcm, &[0; 16], 14))
            .unwrap();
        voices.start(0, false).unwrap();
        let history = History {
            predictor_scale: 0,
            previous: [0, 0],
        };
        let mut block = voices
            .adpcm_addresses(
                0,
                Location::Wii(0x4000),
                &Adpcm {
                    coefficients: [0; 16],
                    initial: history,
                    loop_history: Some(history),
                    gain: 0,
                },
            )
            .unwrap();
        voices.prepare_cycle(0, &mut block).unwrap();
        block.address(0x31, 0x8003);
        block.history(
            0x33,
            History {
                predictor_scale: 7,
                previous: [73, -52],
            },
        );
        let before: [u8; 10] = block.bytes()[0x31 * 2..0x36 * 2].try_into().unwrap();
        assert_eq!(address(&block, BUFFER_END_WORD), 0x8004);
        voices.stop_looping(0).unwrap();
        voices.prepare_cycle(0, &mut block).unwrap();
        assert_eq!(address(&block, BUFFER_END_WORD), 0x800f);
        assert_eq!(&block.bytes()[0x31 * 2..0x36 * 2], &before);
        assert_eq!(block.read_word(0x26) & LOOPED, 0);
        voices.stop_looping(0).unwrap();
        voices.prepare_cycle(0, &mut block).unwrap();
        assert_eq!(address(&block, BUFFER_END_WORD), 0x800f);
    }
}
