use core::sync::atomic::{AtomicI32, AtomicU32, Ordering};

pub(super) const SND_BUFFERSIZE: u32 = 4096;
pub(super) const SAMPLES_PER_TICK: u32 = SND_BUFFERSIZE / 4;

pub(super) struct PlaybackClock {
    paused: AtomicI32,
    pub(super) ticks: AtomicU32,
}

impl PlaybackClock {
    pub(super) const fn new() -> Self {
        Self {
            paused: AtomicI32::new(1),
            ticks: AtomicU32::new(0),
        }
    }

    pub(super) fn reset_playback(&self) {
        // C resets the playback pause state, but preserves its sample clock
        // after the first start and each later reinitialization.
        self.pause(1);
    }

    pub(super) fn pause(&self, pause: i32) {
        self.paused.store(pause, Ordering::Release);
    }

    pub(super) fn is_paused(&self) -> i32 {
        self.paused.load(Ordering::Acquire)
    }

    pub(super) fn advance(&self) {
        self.ticks.fetch_add(1, Ordering::AcqRel);
    }

    pub(super) fn sample_counter(&self) -> u32 {
        self.ticks
            .load(Ordering::Acquire)
            .wrapping_mul(SND_BUFFERSIZE)
            / 4
    }

    pub(super) fn time(&self) -> u32 {
        self.sample_counter() / 48
    }

    pub(super) fn set_time(&self, time: u32) {
        self.ticks
            .store(48u32.wrapping_mul(time), Ordering::Release);
    }
}
