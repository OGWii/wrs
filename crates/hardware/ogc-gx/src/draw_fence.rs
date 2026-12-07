//! State for the untagged PE finish interrupt. Exactly one timed event can
//! be outstanding; observing a late event drains it but does not clear poison.

use core::sync::atomic::{AtomicU8, Ordering};

const READY: u8 = 0;
const WAITING: u8 = 1;
const COMPLETE: u8 = 2;
const POISONED: u8 = 3;
const DRAINED: u8 = 4;

pub(super) struct DrawFence(AtomicU8);

impl DrawFence {
    pub(super) const fn new() -> Self {
        Self(AtomicU8::new(READY))
    }

    fn transition(&self, from: u8, to: u8) -> bool {
        self.0
            .compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub(super) fn can_queue_legacy(&self) -> bool {
        self.0.load(Ordering::Acquire) == READY
    }

    pub(super) fn begin(&self) -> bool {
        self.transition(READY, WAITING)
    }

    pub(super) fn take_completion(&self) -> bool {
        self.transition(COMPLETE, READY)
    }

    pub(super) fn timeout(&self) -> bool {
        self.transition(WAITING, POISONED)
    }

    /// Return false to acknowledge but not deliver an expired finish.
    pub(super) fn on_hardware_finish(&self) -> bool {
        loop {
            match self.0.load(Ordering::Acquire) {
                READY => return true,
                WAITING if self.transition(WAITING, COMPLETE) => return true,
                POISONED if self.transition(POISONED, DRAINED) => return false,
                COMPLETE | DRAINED => return false,
                _ => {}
            }
        }
    }

    pub(super) fn has_drained(&self) -> bool {
        self.0.load(Ordering::Acquire) == DRAINED
    }

    pub(super) fn recover(&self, abort_and_idle_proven: bool) -> bool {
        abort_and_idle_proven && self.transition(DRAINED, READY)
    }
}

pub(super) fn deadline_expired(started: u64, now: u64, limit: u64) -> bool {
    now.wrapping_sub(started) >= limit
}

#[cfg(test)]
mod tests {
    use super::{DrawFence, deadline_expired};

    #[test]
    fn poison_rejects_legacy_and_timed_until_stale_finish_and_proven_abort() {
        let fence = DrawFence::new();
        assert!(fence.begin());
        assert!(fence.timeout());
        assert!(!fence.begin());
        assert!(!fence.can_queue_legacy());
        assert!(!fence.has_drained());
        assert!(!fence.recover(true)); // A reset alone cannot certify the untagged IRQ.
        assert!(!fence.on_hardware_finish());
        assert!(fence.has_drained());
        assert!(!fence.take_completion());
        assert!(!fence.begin());
        assert!(!fence.recover(false));
        assert!(fence.recover(true));
        assert!(fence.begin());
        assert!(!fence.take_completion());
        assert!(fence.on_hardware_finish());
        assert!(fence.take_completion());
    }

    #[test]
    fn completion_that_won_the_deadline_race_is_consumed_once() {
        let fence = DrawFence::new();
        assert!(fence.begin());
        assert!(fence.on_hardware_finish());
        assert!(!fence.timeout());
        assert!(!fence.on_hardware_finish()); // Duplicate assertion isn't a new fence.
        assert!(fence.take_completion());
        assert!(!fence.take_completion());
        assert!(fence.can_queue_legacy());
    }

    #[test]
    fn deadline_uses_elapsed_ticks_across_wrap() {
        assert!(!deadline_expired(u64::MAX - 5, 3, 10));
        assert!(deadline_expired(u64::MAX - 5, 4, 10));
        assert!(deadline_expired(500, 500, 0));
    }
}
