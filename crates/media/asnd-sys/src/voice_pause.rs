use core::sync::atomic::{AtomicI32, Ordering};

pub(super) const VOICE_PAUSE: i32 = 1 << 9;

pub(super) fn set_voice_paused(flags: &AtomicI32, pause: i32) {
    // Do not restore flags cleared by voice completion in the DMA callback.
    if pause != 0 {
        flags.fetch_or(VOICE_PAUSE, Ordering::AcqRel);
    } else {
        flags.fetch_and(!VOICE_PAUSE, Ordering::AcqRel);
    }
}
