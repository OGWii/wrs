// Altered Rust port of libansnd. Copyright (c) 2025-2026 James Sawyer.
// See LICENSE.md and README.md for the original notice and credits.
use crate::{Error, Voices, dsp::ParameterBlock};

/// Voice state reported at the released-image or verified retirement boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum VoiceState {
    Stopped = 0,
    Finished = 1,
    Paused = 2,
    Running = 3,
    Erased = 4,
}

impl Voices<'_> {
    /// Update one released resident voice image and optionally report its state.
    ///
    /// Several queued controls coalesce into one report; another update may
    /// report the same state again. A DSP finish takes precedence. This never
    /// reports a control change before the image has been updated successfully.
    ///
    /// Use this instead of [Self::prepare_cycle] consistently for each voice
    /// whose state you report. The caller still owns cache handoff and must
    /// provide the correct, DSP-released resident image. Do not use this on a
    /// bound stream image; its stream owner must also service its refill queue.
    pub fn prepare_cycle_reporting(
        &mut self,
        id: usize,
        image: &mut ParameterBlock,
    ) -> Result<Option<VoiceState>, Error> {
        let pending = self.voice(id)?.report_pending;
        let finished = self.prepare_cycle(id, image)?;
        let voice = self.slots[id].as_mut().ok_or(Error::Unallocated)?;
        voice.report_pending = false;
        Ok(if finished {
            Some(VoiceState::Finished)
        } else if !pending {
            None
        } else if !voice.running {
            Some(VoiceState::Stopped)
        } else if voice.paused {
            Some(VoiceState::Paused)
        } else {
            Some(VoiceState::Running)
        })
    }

    /// Report Erased synchronously, then release the retiring voice ID.
    ///
    /// Calling [Self::deallocate] only queues retirement. Call this after the
    /// consumer has released every reference to the voice and its samples.
    /// The report executes while the old voice still owns its slot. This API
    /// does not cancel DSP work or establish that release on its own.
    pub fn complete_erase_reporting(
        &mut self,
        id: usize,
        report: impl FnOnce(VoiceState),
    ) -> Result<(), Error> {
        self.complete_erase_after(id, || report(VoiceState::Erased))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Output, dsp::Location::Wii, tests::config};

    #[test]
    fn reports_only_serviced_updates_and_coalesces_controls() {
        let mut voices = Voices::new(Output::Wii48);
        let id = voices.allocate().unwrap();
        voices.configure(id, config(48_000)).unwrap();
        let mut image = voices.pcm_addresses(id, Wii(0x4000)).unwrap();
        assert_eq!(
            voices.prepare_cycle_reporting(id, &mut image),
            Ok(Some(VoiceState::Stopped))
        );
        assert_eq!(voices.prepare_cycle_reporting(id, &mut image), Ok(None));
        voices.start(id, false).unwrap();
        voices.set_paused(id, true, false).unwrap();
        assert_eq!(
            voices.prepare_cycle_reporting(id, &mut image),
            Ok(Some(VoiceState::Paused))
        );
        assert_eq!(voices.prepare_cycle_reporting(id, &mut image), Ok(None));
        voices.set_volume(id, [0.25, 0.5]).unwrap();
        assert_eq!(
            voices.prepare_cycle_reporting(id, &mut image),
            Ok(Some(VoiceState::Paused))
        );
        voices.set_paused(id, false, false).unwrap();
        assert_eq!(
            voices.prepare_cycle_reporting(id, &mut image),
            Ok(Some(VoiceState::Running))
        );
        voices.stop(id).unwrap();
        assert_eq!(
            voices.prepare_cycle_reporting(id, &mut image),
            Ok(Some(VoiceState::Stopped))
        );
    }

    #[test]
    fn erase_report_follows_confirmed_retirement_once() {
        let mut voices = Voices::new(Output::Wii48);
        let id = voices.allocate().unwrap();
        voices.configure(id, config(48_000)).unwrap();
        let mut image = voices.pcm_addresses(id, Wii(0x4000)).unwrap();
        let mut reported = None;
        assert_eq!(
            voices.complete_erase_reporting(id, |_| panic!("still active")),
            Err(Error::InvalidId)
        );
        voices.deallocate(id).unwrap();
        assert_eq!(
            voices.prepare_cycle_reporting(id, &mut image),
            Err(Error::Retiring)
        );
        assert_eq!(voices.allocate(), Ok(1));
        voices
            .complete_erase_reporting(id, |state| reported = Some(state))
            .unwrap();
        assert_eq!(reported, Some(VoiceState::Erased));
        assert_eq!(
            voices.complete_erase_reporting(id, |_| panic!("double report")),
            Err(Error::InvalidId)
        );
        assert_eq!(voices.allocate(), Ok(id));
    }
}
