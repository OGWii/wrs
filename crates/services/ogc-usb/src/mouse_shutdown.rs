//! Stop the worker before its owner releases any resources.

pub(crate) fn stop_worker(
    wake: impl FnOnce() -> i32,
    join: impl FnOnce() -> i32,
) -> Result<(), i32> {
    let wake_status = wake();
    if wake_status != 0 {
        return Err(wake_status);
    }
    let join_status = join();
    if join_status != 0 {
        return Err(join_status);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::stop_worker;
    use core::cell::Cell;

    #[test]
    fn failed_wake_leaves_join_for_a_retry() {
        assert_eq!(stop_worker(|| -5, || panic!("join could block")), Err(-5));
    }

    #[test]
    fn join_error_is_returned_after_wake() {
        let woke = Cell::new(false);
        let status = stop_worker(
            || {
                woke.set(true);
                0
            },
            || {
                assert!(woke.get());
                -6
            },
        );
        assert_eq!(status, Err(-6));
    }

    #[test]
    fn successful_wake_and_join_allow_cleanup() {
        assert_eq!(stop_worker(|| 0, || 0), Ok(()));
    }
}

/// Assigns one non-reused identity to the current mouse discovery session.
/// A host may still hold one-shot registrations from an earlier session.
pub(crate) struct DiscoveryWake {
    last: usize,
    session: Option<core::num::NonZeroUsize>,
    posting: usize,
}

impl DiscoveryWake {
    pub(crate) const fn new() -> Self {
        Self {
            last: 0,
            session: None,
            posting: 0,
        }
    }

    pub(crate) fn ticket(&mut self) -> Option<core::num::NonZeroUsize> {
        if let Some(session) = self.session {
            return Some(session);
        }
        let session = core::num::NonZeroUsize::new(self.last.checked_add(1)?)?;
        self.last = session.get();
        self.session = Some(session);
        Some(session)
    }

    /// Lease the semaphore until a current session's post finishes.
    pub(crate) fn begin_post(&mut self, session: core::num::NonZeroUsize, can_post: bool) -> bool {
        if self.session != Some(session) || !can_post {
            return false;
        }
        let Some(posting) = self.posting.checked_add(1) else {
            return false;
        };
        self.posting = posting;
        true
    }

    pub(crate) fn post_in_progress(&self) -> bool {
        self.posting != 0
    }

    pub(crate) fn finish_post(&mut self) {
        self.posting -= 1;
    }

    pub(crate) fn retire(&mut self) {
        debug_assert!(!self.post_in_progress());
        self.session = None;
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::DiscoveryWake;

    #[test]
    fn replacement_session_rejects_old_notification() {
        let mut wake = DiscoveryWake::new();
        let old = wake.ticket().unwrap();
        assert_eq!(wake.ticket(), Some(old));
        wake.retire();
        assert!(!wake.begin_post(old, true));
        let new = wake.ticket().unwrap();
        assert_ne!(old, new);
        assert!(!wake.begin_post(old, true));
        assert!(wake.begin_post(new, true));
        assert!(wake.post_in_progress());
        wake.finish_post();
        assert!(!wake.post_in_progress());
    }

    #[test]
    fn every_inflight_post_must_finish() {
        let mut wake = DiscoveryWake::new();
        let current = wake.ticket().unwrap();
        assert!(wake.begin_post(current, true));
        assert!(wake.begin_post(current, true));
        wake.finish_post();
        assert!(wake.post_in_progress());
        wake.finish_post();
        assert!(!wake.post_in_progress());
    }

    #[test]
    fn stopping_suppresses_notifications_and_identity_never_wraps() {
        let mut wake = DiscoveryWake::new();
        wake.last = usize::MAX - 1;
        let ticket = wake.ticket().unwrap();
        assert_eq!(ticket.get(), usize::MAX);
        assert!(!wake.begin_post(ticket, false));
        assert!(!wake.post_in_progress());
        assert_eq!(wake.ticket(), Some(ticket));
        wake.retire();
        assert!(wake.ticket().is_none());
        assert!(!wake.begin_post(ticket, true));
    }
}
