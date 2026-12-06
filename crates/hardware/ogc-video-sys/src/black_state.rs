use core::sync::atomic::{AtomicU32, Ordering};

const UNCHANGED: u32 = 0;
const VISIBLE: u32 = 1;
const BLACK: u32 = 2;

/// C's pending and flushed vertical blanking state. The VI driver excludes
/// interrupts across each flush and services updates inside the retrace IRQ.
pub(super) struct BlackState {
    staged: AtomicU32,
    flushed: AtomicU32,
}

const PENDING: u32 = 4;

impl BlackState {
    pub(super) const fn new() -> Self {
        Self {
            staged: AtomicU32::new(UNCHANGED),
            flushed: AtomicU32::new(BLACK),
        }
    }

    pub(super) fn reset(&self) {
        self.staged.store(UNCHANGED, Ordering::Relaxed);
        self.flushed.store(BLACK, Ordering::Relaxed);
    }

    pub(super) fn stage(&self, black: bool) {
        self.staged
            .store(if black { BLACK } else { VISIBLE }, Ordering::Relaxed);
    }

    pub(super) fn flush(&self) {
        let staged = self.staged.swap(UNCHANGED, Ordering::Relaxed);
        if staged != UNCHANGED {
            self.flushed.store(staged | PENDING, Ordering::Relaxed);
        }
    }

    pub(super) fn take_update(&self, eligible_flush: bool, mode_pending: bool) -> Option<bool> {
        if !eligible_flush {
            return None;
        }
        let flushed = self.flushed.fetch_and(!PENDING, Ordering::Relaxed);
        (mode_pending || flushed & PENDING != 0).then_some(flushed & !PENDING == BLACK)
    }
}

#[cfg(test)]
mod tests {
    use super::BlackState;

    #[test]
    fn a_black_change_requires_flush_and_eligible_retrace() {
        let state = BlackState::new();
        state.stage(false);
        assert_eq!(state.take_update(true, false), None);
        state.flush();
        assert_eq!(state.take_update(false, false), None);
        assert_eq!(state.take_update(true, false), Some(false));
        assert_eq!(state.take_update(true, false), None);
    }

    #[test]
    fn staging_does_not_replace_a_flushed_update() {
        let state = BlackState::new();
        state.stage(false);
        state.flush();
        state.stage(true);
        assert_eq!(state.take_update(true, true), Some(false));
        assert_eq!(state.take_update(true, true), Some(false));
        state.flush();
        assert_eq!(state.take_update(true, false), Some(true));
    }

    #[test]
    fn later_flush_wins_and_reset_discards_both_pending_values() {
        let state = BlackState::new();
        state.stage(false);
        state.flush();
        state.stage(true);
        state.flush();
        assert_eq!(state.take_update(true, false), Some(true));
        state.stage(false);
        state.flush();
        state.stage(true);
        state.reset();
        state.flush();
        assert_eq!(state.take_update(true, false), None);
        assert_eq!(state.take_update(true, true), Some(true));
    }
}
