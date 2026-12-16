//! Synchronous stock ES removal for one ordinary channel and one exact
//! unbound ticket. This does not grant authority, verify the package or
//! supply a backup. The caller must hold exclusive initialized ES access,
//! recheck the installed title and all owned data before each destructive
//! call, and independently verify absence afterward. Do not use on a title
//! with save data, recovery duties or other protection. No implicit retry,
//! rollback or IOS writes on drop.

#[cfg(target_arch = "powerpc")]
use crate::{
    import,
    sys::{self, ES_EINVAL},
};
#[cfg(target_arch = "powerpc")]
use core::sync::atomic::Ordering;

// Standalone host test includes the real shared title predicate.
#[cfg(all(test, not(target_arch = "powerpc")))]
#[path = "import.rs"]
mod import;
#[cfg(all(test, not(target_arch = "powerpc")))]
const ES_EINVAL: i32 = -0x1004;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    Ticket,
    Contents,
    Title,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Phase {
    Ready(Step),
    Failed,
    AwaitingVerification,
    Verified,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Identity {
    title: u64,
    ticket: u64,
    device: u32,
}

trait Service {
    type View;
    fn current_title(&mut self) -> Result<u64, i32>;
    fn count(&mut self, title: u64) -> Result<u32, i32>;
    fn view(&mut self, title: u64) -> Result<(Self::View, Identity), i32>;
    fn delete(&mut self, title: u64, step: Step, view: Option<&Self::View>) -> i32;
}

/// Query the current ES title, rejecting a missing or invalid identity.
/// This observation does not establish caller authority.
#[cfg(target_arch = "powerpc")]
pub fn active_title() -> Result<u64, i32> {
    let mut title = 0;
    // SAFETY: initialized, aligned writable u64 for the synchronous ES query.
    let rc = unsafe { sys::get_title_id(&mut title) };
    match (rc, title) {
        (0, 0) => Err(ES_EINVAL),
        (0, _) => Ok(title),
        _ => Err(rc),
    }
}

#[cfg(target_arch = "powerpc")]
struct Stock;

#[cfg(target_arch = "powerpc")]
#[repr(C, align(32))]
struct View(sys::Tikview);

#[cfg(target_arch = "powerpc")]
impl Service for Stock {
    type View = View;

    fn current_title(&mut self) -> Result<u64, i32> {
        active_title()
    }

    fn count(&mut self, title: u64) -> Result<u32, i32> {
        let mut count = 0;
        // SAFETY: initialized, aligned writable u32 for the blocking call.
        let rc = unsafe { sys::get_num_ticket_views(title, &mut count) };
        if rc == 0 { Ok(count) } else { Err(rc) }
    }

    fn view(&mut self, title: u64) -> Result<(View, Identity), i32> {
        let mut view = View(sys::Tikview::default());
        // SAFETY: one initialized SDK view at offset 0 of a 32-byte aligned
        // wrapper. The matching count is exactly one; no pointer escapes.
        let rc = unsafe { sys::get_ticket_views(title, &mut view.0, 1) };
        if rc != 0 {
            return Err(rc);
        }
        let identity = Identity {
            title: view.0.titleid,
            ticket: view.0.ticketid,
            device: view.0.devicetype,
        };
        Ok((view, identity))
    }

    fn delete(&mut self, title: u64, step: Step, view: Option<&View>) -> i32 {
        match (step, view) {
            // SAFETY: the checked view from ES is still live, 32-byte
            // aligned and unchanged until this blocking call returns.
            (Step::Ticket, Some(view)) => unsafe { sys::delete_ticket(&view.0) },
            (Step::Contents, None) => sys::delete_title_content(title),
            (Step::Title, None) => sys::delete_title(title),
            _ => ES_EINVAL,
        }
    }
}

/// One non-cloneable transaction. Any failed or abandoned mutation keeps
/// both high-level channel operations unavailable for this process.
#[must_use]
pub struct ChannelRemoval {
    expected: Identity,
    phase: Phase,
    caller: Option<u64>,
}

impl ChannelRemoval {
    /// Reserve the same process lease as ChannelImport without writing.
    /// The title and ticket must come from the authorized, reviewed source.
    #[cfg(target_arch = "powerpc")]
    pub fn prepare(title: u64, ticket: u64) -> Result<Self, i32> {
        import::RESERVED
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| ES_EINVAL)?;
        let session = Self::new(title, ticket);
        if session.is_err() {
            import::RESERVED.store(false, Ordering::Release);
        }
        session
    }

    fn new(title: u64, ticket: u64) -> Result<Self, i32> {
        if !import::ordinary_channel(title) || ticket == 0 {
            return Err(ES_EINVAL);
        }
        Ok(Self {
            expected: Identity {
                title,
                ticket,
                device: 0,
            },
            phase: Phase::Ready(Step::Ticket),
            caller: None,
        })
    }

    fn advance(&mut self, step: Step, io: &mut impl Service) -> Result<(), i32> {
        if self.phase != Phase::Ready(step) {
            return Err(ES_EINVAL);
        }
        // No step may retry after an inconsistent observation or IOS error.
        self.phase = Phase::Failed;
        let title = self.expected.title;
        let caller = io.current_title()?;
        if caller == 0 || caller == title || self.caller.is_some_and(|previous| previous != caller)
        {
            return Err(ES_EINVAL);
        }
        self.caller = Some(caller);
        let count = io.count(title)?;
        let view = match (step, count) {
            (Step::Ticket, 1) => {
                let (raw, identity) = io.view(title)?;
                if identity != self.expected || io.count(title)? != 1 {
                    return Err(ES_EINVAL);
                }
                Some(raw)
            }
            (Step::Contents | Step::Title, 0) => None,
            _ => return Err(ES_EINVAL),
        };
        let rc = io.delete(title, step, view.as_ref());
        if rc != 0 {
            return Err(rc);
        }
        self.phase = match step {
            Step::Ticket => Phase::Ready(Step::Contents),
            Step::Contents => Phase::Ready(Step::Title),
            Step::Title => Phase::AwaitingVerification,
        };
        Ok(())
    }

    /// Requery and delete the sole matching unbound ticket.
    #[cfg(target_arch = "powerpc")]
    pub fn delete_ticket(&mut self) -> Result<(), i32> {
        self.advance(Step::Ticket, &mut Stock)
    }

    /// Require zero remaining tickets and delete this title's content.
    #[cfg(target_arch = "powerpc")]
    pub fn delete_contents(&mut self) -> Result<(), i32> {
        self.advance(Step::Contents, &mut Stock)
    }

    /// Require zero remaining tickets and remove only this title.
    #[cfg(target_arch = "powerpc")]
    pub fn delete_title(&mut self) -> Result<(), i32> {
        self.advance(Step::Title, &mut Stock)
    }

    /// Release the lease only after the caller independently established
    /// complete absence of the title, ticket and all owned content.
    pub fn finish_verified(mut self) -> Result<(), i32> {
        if self.phase != Phase::AwaitingVerification {
            return Err(ES_EINVAL);
        }
        self.phase = Phase::Verified;
        Ok(())
    }

    fn releasable(&self) -> bool {
        matches!(self.phase, Phase::Ready(Step::Ticket) | Phase::Verified)
    }
}

#[cfg(target_arch = "powerpc")]
impl Drop for ChannelRemoval {
    fn drop(&mut self) {
        if self.releasable() {
            import::RESERVED.store(false, Ordering::Release);
        }
    }
}
#[cfg(all(test, not(target_arch = "powerpc")))]
mod tests {
    use super::*;
    const TITLE: u64 = 0x0001_0001_5445_5354;
    const ID: u64 = 0x24;

    struct Script {
        current: u64,
        before: u32,
        after: u32,
        view: Identity,
        fail: Option<Step>,
        calls: Vec<Step>,
    }

    impl Script {
        fn new() -> Self {
            Self {
                current: 0x100014f484243,
                before: 1,
                after: 1,
                view: Identity {
                    title: TITLE,
                    ticket: ID,
                    device: 0,
                },
                fail: None,
                calls: Vec::new(),
            }
        }
    }

    impl Service for Script {
        type View = Identity;
        fn current_title(&mut self) -> Result<u64, i32> {
            Ok(self.current)
        }
        fn count(&mut self, title: u64) -> Result<u32, i32> {
            assert_eq!(title, TITLE);
            let value = self.before;
            self.before = self.after;
            Ok(value)
        }
        fn view(&mut self, title: u64) -> Result<(Self::View, Identity), i32> {
            assert_eq!(title, TITLE);
            Ok((self.view, self.view))
        }
        fn delete(&mut self, title: u64, step: Step, view: Option<&Self::View>) -> i32 {
            assert_eq!(title, TITLE);
            assert_eq!(view.is_some(), step == Step::Ticket);
            self.calls.push(step);
            if self.fail == Some(step) {
                return -1017;
            }
            if step == Step::Ticket {
                self.before = 0;
                self.after = 0;
            }
            0
        }
    }

    #[test]
    fn refuses_system_loader_empty_and_non_channel_targets() {
        for title in [
            0,
            1,
            0x10000003a,
            0x1000100000000,
            0x1000248414241,
            0x1000148415858,
            0x100014a4f4449,
            0x100014c554c5a,
            0x100014f484243,
            0x10001af1bf516,
        ] {
            assert!(ChannelRemoval::new(title, ID).is_err());
        }
        assert!(ChannelRemoval::new(TITLE, 0).is_err());
    }

    #[test]
    fn refuses_mismatched_or_ambiguous_views_and_count_drift() {
        for i in 0..6 {
            let mut io = Script::new();
            match i {
                0 => io.before = 0,
                1 => io.before = 2,
                2 => io.after = 2,
                3 => io.view.device = 42,
                4 => io.view.title += 1,
                _ => io.view.ticket += 1,
            }
            let mut s = ChannelRemoval::new(TITLE, ID).unwrap();
            assert_eq!(s.advance(Step::Ticket, &mut io), Err(ES_EINVAL));
            assert!(io.calls.is_empty());
        }
    }

    #[test]
    fn never_removes_the_running_title_or_accepts_a_changed_caller() {
        for current in [0, TITLE] {
            let mut io = Script::new();
            io.current = current;
            let mut s = ChannelRemoval::new(TITLE, ID).unwrap();
            assert!(s.advance(Step::Ticket, &mut io).is_err());
            assert!(io.calls.is_empty());
        }
        let mut io = Script::new();
        let mut s = ChannelRemoval::new(TITLE, ID).unwrap();
        s.advance(Step::Ticket, &mut io).unwrap();
        io.current += 1;
        assert!(s.advance(Step::Contents, &mut io).is_err());
        assert_eq!(io.calls, [Step::Ticket]);
    }

    #[test]
    fn strict_order_no_skip_repeat_or_implicit_mutation() {
        let mut io = Script::new();
        let mut s = ChannelRemoval::new(TITLE, ID).unwrap();
        assert!(s.advance(Step::Title, &mut io).is_err());
        assert!(s.advance(Step::Contents, &mut io).is_err());
        assert!(io.calls.is_empty());
        for step in [Step::Ticket, Step::Contents, Step::Title] {
            s.advance(step, &mut io).unwrap();
            assert!(s.advance(step, &mut io).is_err());
        }
        assert_eq!(io.calls, [Step::Ticket, Step::Contents, Step::Title]);
        assert!(!s.releasable());
        s.finish_verified().unwrap();
    }

    #[test]
    fn first_failure_poisoned_even_on_ticket_error() {
        let steps = [Step::Ticket, Step::Contents, Step::Title];
        for (n, fail) in steps.into_iter().enumerate() {
            let mut io = Script::new();
            io.fail = Some(fail);
            let mut s = ChannelRemoval::new(TITLE, ID).unwrap();
            for step in &steps[..n] {
                s.advance(*step, &mut io).unwrap();
            }
            assert_eq!(s.advance(fail, &mut io), Err(-1017));
            assert!(!s.releasable());
            for step in steps {
                assert_eq!(s.advance(step, &mut io), Err(ES_EINVAL));
            }
            assert_eq!(io.calls, steps[..=n]);
            assert!(s.finish_verified().is_err());
        }
    }

    #[test]
    fn no_following_delete_if_a_ticket_reappears() {
        let mut io = Script::new();
        let mut s = ChannelRemoval::new(TITLE, ID).unwrap();
        s.advance(Step::Ticket, &mut io).unwrap();
        io.before = 1;
        assert!(s.advance(Step::Contents, &mut io).is_err());
        assert!(s.advance(Step::Contents, &mut io).is_err());
        assert_eq!(io.calls, [Step::Ticket]);
        assert!(!s.releasable());
    }
}
