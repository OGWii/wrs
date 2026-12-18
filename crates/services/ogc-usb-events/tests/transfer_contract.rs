//! Serialized policy model only. No event observes hardware. The caller must
//! supply independent evidence for controller retirement and final IOS access.
//! Each ticket owns the data request and any associated cancel request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ticket {
    generation: u64,
    serial: u64,
    slot: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Submission {
    #[default]
    Reserved,
    Uncertain,
    Accepted,
    Rejected,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Callback {
    #[default]
    Pending,
    Active,
    Finished,
}

#[derive(Clone, Copy, Debug, Default)]
struct Request {
    submission: Submission,
    replied: bool,
    callback: Callback,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Accept,
    Reject,
    Uncertain,
    Reply,
    Enter,
    Exit,
}
use Step::*;

impl Request {
    fn advance(&mut self, step: Step) -> bool {
        use Submission::{Accepted, Rejected, Reserved};
        match step {
            Accept if matches!(self.submission, Reserved | Submission::Uncertain) => {
                self.submission = Accepted
            }
            Reject
                if matches!(self.submission, Reserved | Submission::Uncertain) && !self.replied =>
            {
                self.submission = Rejected
            }
            Uncertain if self.submission == Reserved => self.submission = Submission::Uncertain,
            Reply if !self.replied && self.submission != Rejected => self.replied = true,
            Enter if self.replied && self.callback == Callback::Pending => {
                self.callback = Callback::Active
            }
            Exit if self.callback == Callback::Active => self.callback = Callback::Finished,
            _ => return false,
        }
        true
    }
    fn drained(self) -> bool {
        self.submission == Submission::Rejected
            || (self.submission == Submission::Accepted
                && self.replied
                && self.callback == Callback::Finished)
    }
}

#[derive(Clone, Copy, Debug)]
enum Event {
    Data(Step),
    Cancel(Step),
    Retired,
    IosDone,
    CacheDone,
}
use Event::*;

#[derive(Clone, Copy, Debug)]
struct Transfer {
    ticket: Ticket,
    endpoint: u8,
    data: Request,
    cancel: Option<Request>,
    retired: bool,
    ios_done: bool,
    cache_done: bool,
    quarantined: bool,
}

impl Transfer {
    fn advance(&mut self, e: Event) -> bool {
        match e {
            Data(step) => return self.data.advance(step),
            Cancel(step) => return self.cancel.as_mut().is_some_and(|r| r.advance(step)),
            Retired if !self.retired => self.retired = true,
            IosDone if !self.ios_done => self.ios_done = true,
            CacheDone if self.retired && self.ios_done && !self.cache_done => {
                self.cache_done = true
            }
            _ => return false,
        }
        true
    }

    fn can_reclaim_transfer(&self) -> bool {
        self.data.drained()
            && self.cancel.is_none_or(Request::drained)
            && (self.data.submission == Submission::Rejected
                || (self.retired && self.ios_done && self.cache_done))
    }
}

struct Session {
    generation: u64,
    serial: u64,
    slots: [Option<Transfer>; 2],
    stopped: bool,
    closed: bool,
    watch_pending: bool,
}

impl Session {
    fn new(generation: u64) -> Self {
        Self {
            generation,
            serial: 0,
            slots: [None; 2],
            stopped: false,
            closed: false,
            watch_pending: false,
        }
    }
    fn reserve(&mut self, endpoint: u8) -> Option<Ticket> {
        if self.stopped {
            return None;
        }
        let slot = self.slots.iter().position(Option::is_none)?;
        self.serial = self.serial.checked_add(1)?;
        let ticket = Ticket {
            slot,
            generation: self.generation,
            serial: self.serial,
        };
        self.slots[slot] = Some(Transfer {
            ticket,
            endpoint,
            data: Request::default(),
            cancel: None,
            retired: false,
            ios_done: false,
            cache_done: false,
            quarantined: false,
        });
        Some(ticket)
    }
    fn stop(&mut self) {
        self.stopped = true;
    }
    fn quarantine(&mut self) {
        self.stop();
        for t in self.slots.iter_mut().flatten() {
            t.quarantined = true;
        }
    }
    // One cancel IPC is retained by its initiating ticket. Peers still need
    // their own replies and retirement evidence. Stop before endpoint cancel.
    fn cancel(&mut self, t: Ticket) -> bool {
        let Some(Some(slot)) = self.slots.get(t.slot) else {
            return false;
        };
        if !self.stopped
            || slot.ticket != t
            || slot.data.submission != Submission::Accepted
            || slot.data.replied
            || self.slots.iter().flatten().any(|other| {
                other.endpoint == slot.endpoint
                    && (other.cancel.is_some()
                        || matches!(
                            other.data.submission,
                            Submission::Reserved | Submission::Uncertain
                        ))
            })
        {
            return false;
        }
        self.slots[t.slot].as_mut().unwrap().cancel = Some(Request::default());
        true
    }
    fn event(&mut self, t: Ticket, e: Event) -> bool {
        let Some(slot) = self.slots.get_mut(t.slot) else {
            return false;
        };
        let Some(active) = slot else { return false };
        if active.ticket != t || !active.advance(e) {
            return false;
        }
        let endpoint = active.endpoint;
        // A cancel affects the endpoint. Keep its peers until the cancel
        // callback exits, even if their own transfer evidence is complete.
        if !self
            .slots
            .iter()
            .flatten()
            .any(|peer| peer.endpoint == endpoint && peer.cancel.is_some_and(|c| !c.drained()))
        {
            for slot in &mut self.slots {
                if slot.is_some_and(|peer| peer.endpoint == endpoint && peer.can_reclaim_transfer())
                {
                    *slot = None;
                }
            }
        }
        true
    }
    fn apply(&mut self, t: Ticket, events: &[Event]) {
        for &e in events {
            assert!(self.event(t, e), "{t:?} {e:?}");
        }
    }
    fn can_reuse_slot(&self, t: Ticket) -> bool {
        self.generation == t.generation && self.slots.get(t.slot).is_some_and(Option::is_none)
    }
    fn can_close_session(&self) -> bool {
        self.stopped && !self.watch_pending && self.slots.iter().all(Option::is_none)
    }
    fn close(&mut self) -> bool {
        if !self.can_close_session() || self.closed {
            return false;
        }
        self.closed = true;
        true
    }
    // This models a single session. All other IOS clients must also drain.
    fn can_reload_ios(&self) -> bool {
        self.closed && self.can_close_session()
    }
}

const FINISH: [Event; 6] = [
    Data(Reply),
    Data(Enter),
    Data(Exit),
    Retired,
    IosDone,
    CacheDone,
];

#[test]
fn normal_reuse_and_stale_identity() {
    let mut s = Session::new(1);
    let t = s.reserve(0x81).unwrap();
    s.apply(t, &[Data(Accept)]);
    s.apply(t, &FINISH);
    assert!(s.can_reuse_slot(t));
    let next = s.reserve(0x81).unwrap();
    assert_eq!(t.slot, next.slot);
    assert!(!s.event(t, Retired));
    assert!(!s.event(t, Data(Reply)));
    s.apply(next, &[Data(Reject)]);
    assert!(!s.close());
    s.stop();
    assert!(s.close());
    let mut fresh = Session::new(2);
    let current = fresh.reserve(0x81).unwrap();
    assert_eq!(current.serial, t.serial);
    assert!(!fresh.event(t, Data(Reject)));
    fresh.serial = u64::MAX;
    assert!(fresh.reserve(2).is_none());
}

#[test]
fn stop_during_submit_and_inline_callback() {
    let mut s = Session::new(1);
    let t = s.reserve(0x81).unwrap();
    s.stop();
    assert!(!s.cancel(t));
    s.apply(t, &FINISH);
    assert!(!s.close());
    assert!(!s.event(t, Data(Reject)));
    s.apply(t, &[Data(Accept)]);
    s.watch_pending = true;
    assert!(!s.close());
    s.watch_pending = false;
    assert!(s.close() && s.can_reload_ios());
}

#[test]
fn cancel_does_not_drain_peer_or_other_endpoint() {
    for ep in [0x81, 0x02] {
        let mut s = Session::new(1);
        let a = s.reserve(0x81).unwrap();
        let b = s.reserve(ep).unwrap();
        assert!(s.reserve(1).is_none());
        s.apply(a, &[Data(Accept)]);
        s.apply(b, &[Data(Step::Uncertain)]);
        s.stop();
        if ep == 0x81 {
            assert!(!s.cancel(a));
        }
        s.apply(b, &[Data(Accept)]);
        assert!(s.cancel(a));
        assert!(!s.cancel(a));
        if ep == 0x81 {
            assert!(!s.cancel(b));
        }
        s.apply(
            a,
            &[Cancel(Accept), Cancel(Reply), Cancel(Enter), Cancel(Exit)],
        );
        s.apply(a, &FINISH);
        assert!(!s.close());
        s.apply(b, &FINISH);
        assert!(s.close());
    }
}

#[test]
fn rejected_cancel_does_not_release_data() {
    let mut s = Session::new(1);
    let t = s.reserve(0x81).unwrap();
    s.apply(t, &[Data(Accept)]);
    s.stop();
    assert!(s.cancel(t));
    s.apply(
        t,
        &[
            Cancel(Reject),
            Data(Reply),
            Data(Enter),
            Data(Exit),
            IosDone,
        ],
    );
    assert!(!s.event(t, CacheDone));
    assert!(!s.event(t, Data(Reply)));
    s.quarantine();
    assert!(!s.close());
    s.apply(t, &[Retired, CacheDone]);
    assert!(s.close());
}

#[test]
fn removal_at_each_stage_preserves_every_unfinished_condition() {
    let events = [
        Cancel(Accept),
        Data(Reply),
        Cancel(Reply),
        Data(Enter),
        Cancel(Enter),
        Data(Exit),
        Cancel(Exit),
        Retired,
        IosDone,
        CacheDone,
    ];
    for cut in 0..events.len() {
        let mut s = Session::new(1);
        let t = s.reserve(0x81).unwrap();
        s.apply(t, &[Data(Accept)]);
        s.stop();
        assert!(s.cancel(t));
        s.apply(t, &events[..cut]);
        s.quarantine();
        assert!(s.slots[t.slot].unwrap().quarantined);
        assert!(!s.can_reuse_slot(t) && !s.close() && !s.can_reload_ios());
        assert!(s.reserve(2).is_none());
        s.apply(t, &events[cut..]);
        assert!(s.close() && s.can_reload_ios());
    }
}

#[test]
fn every_valid_completion_order_requires_all_events() {
    // Interleave two callback chains with either ordering of the two release
    // events. Cache handoff follows both. No IPC transition supplies a release.
    fn visit(t: Transfer, chains: [&[Event]; 3]) -> usize {
        let done = chains.iter().all(|c| c.is_empty());
        assert_eq!(t.can_reclaim_transfer(), done);
        if done {
            return 1;
        }
        let mut count = 0;
        for (i, chain) in chains.iter().enumerate() {
            if let Some((&event, rest)) = chain.split_first() {
                let mut next = t;
                assert!(next.advance(event));
                let mut remaining = chains;
                remaining[i] = rest;
                count += visit(next, remaining);
            }
        }
        count
    }
    let mut s = Session::new(1);
    let t = s.reserve(0x81).unwrap();
    s.apply(t, &[Data(Accept)]);
    s.stop();
    assert!(s.cancel(t));
    s.apply(t, &[Cancel(Accept)]);
    for release in [[Retired, IosDone, CacheDone], [IosDone, Retired, CacheDone]] {
        assert_eq!(
            visit(
                s.slots[t.slot].unwrap(),
                [
                    &FINISH[..3],
                    &[Cancel(Reply), Cancel(Enter), Cancel(Exit)],
                    &release
                ]
            ),
            1680
        );
    }
}

#[test]
fn peer_finishes_before_cancel_callback() {
    for endpoint in [0x81, 2] {
        let mut s = Session::new(1);
        let a = s.reserve(0x81).unwrap();
        let b = s.reserve(endpoint).unwrap();
        for t in [a, b] {
            s.apply(t, &[Data(Accept)]);
        }
        s.stop();
        assert!(s.cancel(a));
        s.apply(a, &[Cancel(Reply), Cancel(Enter), Cancel(Accept)]);
        s.apply(b, &FINISH);
        assert_eq!(s.can_reuse_slot(b), endpoint != 0x81);
        s.apply(a, &[Cancel(Exit)]);
        assert!(s.can_reuse_slot(b));
        assert!(!s.close());
        s.apply(a, &FINISH);
        assert!(s.close());
    }
}

#[test]
fn loss_during_submit_needs_positive_evidence() {
    let mut s = Session::new(9);
    let t = s.reserve(0x81).unwrap();
    s.quarantine();
    s.apply(t, &[Data(Step::Uncertain)]);
    assert!(!s.close());
    assert!(!s.cancel(t));
    s.apply(
        t,
        &[Data(Accept), Data(Reply), Data(Enter), Data(Exit), IosDone],
    );
    assert!(!s.can_reload_ios() && !s.close());
    assert!(!s.event(t, CacheDone));
    s.apply(t, &[Retired, CacheDone]);
    assert!(s.close());
}

// The scheduler above permits arbitrary callback order. This separate layer
// models a receive operation whose client may inspect data on callback entry.
#[derive(Clone, Copy)]
enum Route {
    Direct,
    Private,
}

struct Receive {
    transfer: Transfer,
    route: Route,
    destination: [u8; 4],
    delivered: Option<usize>,
}

impl Receive {
    fn new(route: Route) -> Self {
        let mut s = Session::new(1);
        let t = s.reserve(0x81).unwrap();
        Self {
            transfer: s.slots[t.slot].unwrap(),
            route,
            destination: [99; 4],
            delivered: None,
        }
    }

    // Only a platform adapter with a proven mapping may supply these facts.
    fn reply(&mut self, controller: bool, ios: bool) -> bool {
        self.transfer.advance(Data(Reply))
            && (!controller || self.transfer.advance(Retired))
            && (!ios || self.transfer.advance(IosDone))
    }

    fn deliver(&mut self, result: i32, dma: &[u8]) -> bool {
        let t = &mut self.transfer;
        if !t.cache_done || !t.data.replied || t.data.callback != Callback::Pending {
            return false;
        }
        let count = usize::try_from(result)
            .ok()
            .filter(|&n| n <= self.destination.len() && n <= dma.len());
        if let (Route::Private, Some(n)) = (self.route, count) {
            self.destination[..n].copy_from_slice(&dma[..n]);
        }
        // Direct reads expose a prefix of dma itself. Errors expose no slice.
        self.delivered = count;
        t.advance(Data(Enter))
    }
}

#[test]
fn reply_can_supply_multiple_facts_only_when_proven() {
    for controller in [false, true] {
        for ios in [false, true] {
            let mut r = Receive::new(Route::Private);
            assert!(r.reply(controller, ios));
            assert!(!r.reply(true, true));
            assert!(!r.deliver(2, &[1, 2]));
            assert_eq!(r.transfer.advance(CacheDone), controller && ios);
            assert_eq!(r.deliver(2, &[1, 2]), controller && ios);
            assert!(!r.transfer.can_reclaim_transfer());
            if controller && ios {
                assert!(r.transfer.advance(Data(Exit)));
                // Inline callback finished before the submitter returned.
                assert!(!r.transfer.can_reclaim_transfer());
                assert!(r.transfer.advance(Data(Accept)));
                assert!(r.transfer.can_reclaim_transfer());
            } else {
                assert_eq!(r.destination, [99; 4]);
            }
        }
    }
}

#[test]
fn data_validity_does_not_control_lifetime() {
    for route in [Route::Direct, Route::Private] {
        for (rc, expected) in [
            (-7022, None),
            (-1, None),
            (0, Some(0)),
            (2, Some(2)),
            (4, Some(4)),
            (5, None),
            (i32::MAX, None),
        ] {
            let mut r = Receive::new(route);
            assert!(r.transfer.advance(Data(Accept)));
            assert!(r.reply(true, true));
            assert!(r.transfer.advance(CacheDone));
            assert!(r.deliver(rc, &[1, 2, 3, 4]));
            assert_eq!(r.delivered, expected);
            assert!(!r.deliver(4, &[0; 4]));
            match (route, rc) {
                (Route::Private, 2) => assert_eq!(r.destination, [1, 2, 99, 99]),
                (Route::Private, 4) => assert_eq!(r.destination, [1, 2, 3, 4]),
                _ => assert_eq!(r.destination, [99; 4]),
            }
            assert!(!r.transfer.can_reclaim_transfer());
            assert!(r.transfer.advance(Data(Exit)));
            assert!(r.transfer.can_reclaim_transfer());
        }
    }
}

#[test]
fn exhausted_pool_cannot_recycle_uncertain_storage() {
    let mut s = Session::new(3);
    let a = s.reserve(0x81).unwrap();
    let b = s.reserve(0x82).unwrap();
    s.apply(a, &[Data(Uncertain)]);
    s.apply(b, &[Data(Accept), Data(Reply), Data(Enter)]);
    assert!(s.reserve(0x83).is_none());
    s.quarantine();
    assert!(!s.close());
    s.apply(a, &[Data(Reject)]);
    assert!(s.can_reuse_slot(a));
    assert!(s.reserve(0x83).is_none());
    s.apply(b, &[Retired, IosDone, CacheDone]);
    assert!(!s.close());
    s.apply(b, &[Data(Exit)]);
    assert!(s.close());
    let mut next = Session::new(4);
    let current = next.reserve(0x81).unwrap();
    assert!(!next.event(a, Data(Reply)));
    assert!(!next.event(b, Data(Exit)));
    next.apply(current, &[Data(Reject)]);
    next.serial = u64::MAX;
    assert!(next.reserve(0x81).is_none());
}

#[test]
fn invalid_or_repeated_reply_cannot_complete_another_request() {
    let mut s = Session::new(4);
    let a = s.reserve(0x81).unwrap();
    let b = s.reserve(2).unwrap();
    for t in [a, b] {
        s.apply(t, &[Data(Accept)]);
    }
    s.stop();
    for slot in [s.slots.len(), usize::MAX] {
        let invalid = Ticket { slot, ..a };
        assert!(!s.event(invalid, Data(Reply)));
        assert!(!s.cancel(invalid));
        assert!(!s.can_reuse_slot(invalid));
    }
    assert!(!s.event(Ticket { slot: b.slot, ..a }, Data(Reply)));
    s.apply(a, &[Data(Reply), Data(Enter)]);
    assert!(!s.event(a, Data(Reply)));
    s.apply(b, &FINISH);
    assert!(!s.close());
    s.apply(a, &[Retired, IosDone, CacheDone, Data(Exit)]);
    assert!(!s.event(a, Data(Exit)));
    assert!(s.close());
    assert!(!s.close());
}

#[test]
fn mouse_worker_exit_is_independent_of_report_and_callback() {
    for result in [-1, 0, 1, 2, 3, 4, 5] {
        let mut s = Session::new(2);
        let t = s.reserve(0x81).unwrap();
        s.apply(t, &[Data(Accept)]);
        s.stop();
        // Removal, shutdown and stale wakeups provide no request evidence.
        for _ in 0..3 {
            assert!(!s.event(t, Data(Enter)));
            assert!(!s.close());
            assert!(s.reserve(0x81).is_none());
        }
        let mut r = Receive::new(Route::Private);
        r.transfer = s.slots[t.slot].unwrap();
        assert!(!r.deliver(result, &[1; 4]));
        assert!(r.reply(true, true));
        assert!(r.transfer.advance(CacheDone));
        assert!(r.deliver(result, &[1; 4]));
        assert_eq!(
            r.delivered.is_some_and(|n| n >= 3),
            (3..=4).contains(&result)
        );
        s.slots[t.slot] = Some(r.transfer);
        assert!(!s.close());
        s.apply(t, &[Data(Exit)]);
        assert!(s.close());
    }
}
