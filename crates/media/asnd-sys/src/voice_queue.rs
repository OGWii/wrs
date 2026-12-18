use core::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

use super::{SND_BUSY, SND_INVALID, SND_OK};

pub(super) const VOICE_UPDATEADD: i32 = 1 << 12;
pub(super) const VOICE_UPDATE: i32 = 1 << 11;
pub(super) const VOICE_SETLOOP: i32 = 1 << 8;
pub(super) fn voice_active(flags: i32) -> bool {
    (flags >> 16) != 0
}

pub(super) struct VoiceQueueSlot<'a> {
    pub(super) flags: &'a AtomicI32,
    pub(super) owner: &'a AtomicUsize,
    pub(super) start: &'a AtomicUsize,
    pub(super) end: &'a AtomicUsize,
}

impl VoiceQueueSlot<'_> {
    fn allows_add(&self, owner: Option<usize>, flags: i32) -> bool {
        owner.is_none_or(|id| self.owner.load(Ordering::Acquire) == id)
            && (flags & (VOICE_UPDATE | VOICE_UPDATEADD)) == 0
            && voice_active(flags)
    }

    pub(super) fn add(
        &self,
        owner: Option<usize>,
        start: usize,
        size: usize,
        flush: impl FnOnce(),
    ) -> i32 {
        // C rejects an inactive or updating voice before any cache operation.
        // This snapshot is not a reservation; recheck after the cache operation.
        {
            let _guard = ogc_sys::InterruptGuard::new();
            let flags = self.flags.load(Ordering::Acquire);
            if !self.allows_add(owner, flags) {
                return SND_INVALID;
            }
        }
        flush();
        let _guard = ogc_sys::InterruptGuard::new();
        let flags = self.flags.load(Ordering::Acquire);
        if !self.allows_add(owner, flags) {
            return SND_INVALID;
        }
        if self.start.load(Ordering::Acquire) != 0 {
            return SND_BUSY;
        }
        self.start.store(start, Ordering::Release);
        self.end.store(start.wrapping_add(size), Ordering::Release);
        self.flags.store(
            (flags & !VOICE_SETLOOP) | VOICE_UPDATEADD,
            Ordering::Release,
        );
        SND_OK
    }
}
