//! Executable proposal for one serialized USB session. No IOS operation
//! implements this contract yet. Each slot represents all retained resources.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ticket(usize, u64);

#[derive(Default)]
struct Slot {
    current: Option<Ticket>,
    cancel: Option<Ticket>,
    quarantined: bool,
}

#[derive(Default)]
struct Session {
    slots: [Slot; 2],
    stopped: bool,
    serial: u64,
    stale: usize,
}

impl Session {
    // Reserve under the submission gate before IOS can call back.
    fn reserve(&mut self) -> Option<Ticket> {
        if self.stopped {
            return None;
        }
        let index = self.slots.iter().position(|s| s.current.is_none())?;
        self.serial = self.serial.checked_add(1)?;
        let ticket = Ticket(index, self.serial);
        self.slots[index].current = Some(ticket);
        Some(ticket)
    }

    fn stop(&mut self) {
        self.stopped = true;
    }

    fn start_cancel(&mut self, ticket: Ticket) -> bool {
        let slot = &mut self.slots[ticket.0];
        if !self.stopped || slot.current != Some(ticket) || slot.cancel.is_some() {
            return false;
        }
        slot.cancel = Some(ticket);
        true
    }

    fn deadline(&mut self) {
        self.stop();
        for slot in &mut self.slots {
            slot.quarantined = slot.current.is_some() || slot.cancel.is_some();
        }
    }

    // Only use after final callback access or proven submission rejection.
    // The cancel IPC owns separate resources, even after data completion.
    fn terminal(&mut self, ticket: Ticket, cancel: bool) {
        let slot = &mut self.slots[ticket.0];
        if cancel && slot.cancel == Some(ticket) {
            slot.cancel = None;
        } else if !cancel && slot.current == Some(ticket) {
            slot.current = None;
        } else {
            self.stale += 1;
            return;
        }
        slot.quarantined &= slot.current.is_some() || slot.cancel.is_some();
    }

    fn can_close(&self) -> bool {
        self.stopped
            && self
                .slots
                .iter()
                .all(|s| s.current.is_none() && s.cancel.is_none())
    }
}

#[test]
fn drain_waits_for_both_callbacks_in_either_order() {
    for first in [false, true] {
        let mut session = Session::default();
        let rx = session.reserve().unwrap();
        let tx = session.reserve().unwrap();
        assert_eq!(session.reserve(), None);
        session.stop();
        assert!(session.start_cancel(rx));
        assert!(!session.start_cancel(rx));
        session.deadline();
        session.terminal(tx, false);
        session.terminal(rx, first);
        session.terminal(rx, first);
        assert_eq!(session.stale, 1);
        assert!(session.slots[rx.0].quarantined);
        assert!(!session.can_close());
        assert_eq!(session.reserve(), None);
        session.terminal(rx, !first);
        assert!(session.can_close());
        assert!(!session.slots[rx.0].quarantined);
    }
}

#[test]
fn late_reply_cannot_release_reused_slot() {
    let mut session = Session::default();
    let old = session.reserve().unwrap();
    session.terminal(old, false);
    let new = session.reserve().unwrap();
    assert_eq!(old.0, new.0);
    session.deadline();
    session.terminal(old, false);
    assert!(!session.start_cancel(old));
    assert!(!session.can_close());
    assert_eq!(session.stale, 1);
    session.terminal(new, false);
    assert!(session.can_close());
}

#[test]
fn generation_exhaustion_fails_closed() {
    let mut session = Session {
        serial: u64::MAX,
        ..Session::default()
    };
    assert_eq!(session.reserve(), None);
    assert!(!session.can_close());
    session.stop();
    assert!(session.can_close());
}
