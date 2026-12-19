use core::sync::atomic::{AtomicI32, Ordering};

use super::stereo_volume::VOICE_VOLUPDATE;
use super::voice_queue::{VOICE_UPDATE, VOICE_UPDATEADD};

pub(super) const VOICE_PAUSE: i32 = 1 << 9;

pub(super) fn set_voice_paused(flags: &AtomicI32, pause: i32) {
    // Do not restore flags cleared by voice completion in the DMA callback.
    if pause != 0 {
        flags.fetch_or(VOICE_PAUSE, Ordering::AcqRel);
    } else {
        flags.fetch_and(!VOICE_PAUSE, Ordering::AcqRel);
    }
}

pub(super) fn clear_pending_voice_flags(word: &AtomicI32, mut flags: i32) -> i32 {
    if (flags & VOICE_UPDATE) != 0 {
        // New voice admission clears a pause set before the first pass.
        let clear_mask = !(VOICE_UPDATE | VOICE_VOLUPDATE | VOICE_PAUSE | VOICE_UPDATEADD);
        word.fetch_and(clear_mask, Ordering::AcqRel);
        flags &= clear_mask;
    } else if (flags & VOICE_VOLUPDATE) != 0 {
        word.fetch_and(!VOICE_VOLUPDATE, Ordering::AcqRel);
        flags &= !VOICE_VOLUPDATE;
    }

    flags
}
