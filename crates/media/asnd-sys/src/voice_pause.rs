use core::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

use super::stereo_volume::VOICE_VOLUPDATE;
use super::voice_queue::{VOICE_UPDATE, VOICE_UPDATEADD, voice_active};

pub(super) const VOICE_PAUSE: i32 = 1 << 9;

pub(super) fn set_voice_paused(flags: &AtomicI32, pause: i32) {
    // Do not restore flags cleared by voice completion in the DMA callback.
    if pause != 0 {
        flags.fetch_or(VOICE_PAUSE, Ordering::AcqRel);
    } else {
        flags.fetch_and(!VOICE_PAUSE, Ordering::AcqRel);
    }
}

pub(super) fn clear_pending_voice_flags(word: &AtomicI32, owner: &AtomicUsize) -> Option<i32> {
    // Check the current slot and consume the update in one transaction.
    // A completion or replacement must not split the flags and owner snapshot.
    let _guard = ogc_sys::InterruptGuard::new();
    let mut flags = word.load(Ordering::Acquire);
    if !voice_active(flags) {
        return None;
    }
    if (flags & VOICE_UPDATE) != 0 {
        // C clears a raw voice pause on admission. An owned voice retains
        // the explicit pause requested before its first pass.
        let mut clear = VOICE_UPDATE | VOICE_VOLUPDATE | VOICE_UPDATEADD;
        if owner.load(Ordering::Acquire) == 0 {
            clear |= VOICE_PAUSE;
        }
        let clear_mask = !clear;
        word.fetch_and(clear_mask, Ordering::AcqRel);
        flags &= clear_mask;
    } else if (flags & VOICE_VOLUPDATE) != 0 {
        word.fetch_and(!VOICE_VOLUPDATE, Ordering::AcqRel);
        flags &= !VOICE_VOLUPDATE;
    }

    Some(flags)
}
