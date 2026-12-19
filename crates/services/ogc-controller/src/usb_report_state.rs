//! Ownership handoff for a USB report buffer retained until IOS completion.
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

const IDLE: u32 = 0;
const PENDING: u32 = 1;
const READY: u32 = 2;
const READING: u32 = 3;
const COMPLETING: u32 = 4;
const RELEASING: u32 = u32::MAX;

pub(crate) struct UsbReportState {
    phase: AtomicU32,
    result: AtomicI32,
}

impl UsbReportState {
    pub(crate) const fn new() -> Self {
        Self {
            phase: AtomicU32::new(IDLE),
            result: AtomicI32::new(0),
        }
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.phase.load(Ordering::Acquire) == IDLE
    }

    /// Only an idle buffer can be submitted to IOS.
    pub(crate) fn start(&self) -> bool {
        self.phase
            .compare_exchange(IDLE, PENDING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// Publishes the result after IOS has finished writing the buffer.
    pub(crate) fn complete(&self, result: i32) {
        if self
            .phase
            .compare_exchange(PENDING, COMPLETING, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        self.result.store(result, Ordering::Relaxed);
        self.phase.store(READY, Ordering::Release);
    }

    /// Claims a completed buffer for copying. Call release after the copy.
    pub(crate) fn take_result(&self) -> Option<i32> {
        if self
            .phase
            .compare_exchange(READY, READING, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return None;
        }
        let result = self.result.load(Ordering::Relaxed);
        Some(result)
    }

    pub(crate) fn release(&self) {
        self.phase.store(IDLE, Ordering::Release);
    }
}

/// The write slot can track one cancel command when no output is in flight.
#[derive(PartialEq, Eq)]
pub(crate) enum UsbReadCancellation {
    None,
    Pending,
    Accepted,
}

impl UsbReadCancellation {
    pub(crate) const fn new() -> Self {
        Self::None
    }

    pub(crate) fn request(
        &mut self,
        read: &UsbReportState,
        write: &UsbReportState,
        submit: impl FnOnce() -> i32,
    ) -> Option<i32> {
        if *self != Self::None || read.phase.load(Ordering::Acquire) != PENDING || !write.start() {
            return None;
        }
        let result = submit();
        if result < 0 {
            write.release();
        } else {
            *self = Self::Pending;
        }
        Some(result)
    }

    /// Distinguish cancel completion from a normal output report.
    pub(crate) fn complete(&mut self, result: i32) -> bool {
        if *self != Self::Pending {
            return false;
        }
        *self = if result < 0 {
            Self::None
        } else {
            Self::Accepted
        };
        true
    }
}

/// Coordinates the single IOS USB request owner across controller managers.
///
/// A manager keeps its token until every request and descriptor is retired.
pub(crate) struct UsbBusOwnership {
    owner: AtomicU32,
    retiring: AtomicU32,
    retirement_ready: AtomicU32,
}

impl UsbBusOwnership {
    pub(crate) const fn new() -> Self {
        Self {
            owner: AtomicU32::new(0),
            retiring: AtomicU32::new(0),
            retirement_ready: AtomicU32::new(0),
        }
    }

    pub(crate) fn try_acquire(&self, owner: u32) -> bool {
        owner != 0
            && owner != RELEASING
            && self
                .owner
                .compare_exchange(0, owner, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
    }

    pub(crate) fn owner(&self) -> u32 {
        self.owner.load(Ordering::Acquire)
    }

    pub(crate) fn begin_retirement(&self, owner: u32) -> bool {
        owner != 0
            && owner != RELEASING
            && self.owner() == owner
            && match self
                .retiring
                .compare_exchange(0, owner, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => true,
                Err(current) => current == owner,
            }
    }

    pub(crate) fn is_retiring(&self) -> bool {
        self.retiring.load(Ordering::Acquire) != 0
    }

    /// Publishes that all descriptors have moved into static retirement slots.
    pub(crate) fn finish_retirement(&self, owner: u32) -> bool {
        owner != 0
            && owner != RELEASING
            && self.owner() == owner
            && self.retiring.load(Ordering::Acquire) == owner
            && self
                .retirement_ready
                .compare_exchange(0, owner, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
    }

    pub(crate) fn retirement_ready(&self) -> bool {
        let owner = self.retiring.load(Ordering::Acquire);
        owner != 0 && self.retirement_ready.load(Ordering::Acquire) == owner
    }

    pub(crate) fn release(&self, owner: u32) -> bool {
        if !self.begin_release(owner) {
            return false;
        }
        self.finish_release();
        true
    }

    /// Reserves the bus while the retirement markers are cleared.
    /// Acquisition stays blocked until `finish_release` publishes owner zero.
    fn begin_release(&self, owner: u32) -> bool {
        owner != 0
            && owner != RELEASING
            && self
                .owner
                .compare_exchange(owner, RELEASING, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
    }

    fn finish_release(&self) {
        self.retiring.store(0, Ordering::Release);
        self.retirement_ready.store(0, Ordering::Release);
        self.owner.store(0, Ordering::Release);
    }

    /// Releases ownership only after requests and descriptors have retired.
    pub(crate) fn release_when_drained(
        &self,
        owner: u32,
        requests_idle: bool,
        descriptors_closed: bool,
    ) -> bool {
        requests_idle && descriptors_closed && self.release(owner)
    }
}

/// Serializes main-thread workers that drain orphaned requests and descriptors.
pub(crate) struct UsbRetirementWorker(AtomicBool);

impl UsbRetirementWorker {
    pub(crate) const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    pub(crate) fn try_lock(&self) -> Option<UsbRetirementWorkerGuard<'_>> {
        self.0
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| UsbRetirementWorkerGuard(self))
    }
}

pub(crate) struct UsbRetirementWorkerGuard<'a>(&'a UsbRetirementWorker);

impl Drop for UsbRetirementWorkerGuard<'_> {
    fn drop(&mut self) {
        self.0.0.store(false, Ordering::Release);
    }
}

pub(crate) const fn usb_device_id_is_owned(
    fd: i32,
    tracked: UsbHotplugIdentity,
    candidate: UsbHotplugIdentity,
) -> bool {
    // Legacy OH0 uses zero for every descriptor and opens by vendor/product.
    // For V5, retain the IOS ID claim across discovery-token changes until close.
    fd >= 0
        && tracked.device_id == candidate.device_id
        && (tracked.device_id != 0
            || (tracked.vid == candidate.vid && tracked.pid == candidate.pid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_report_does_not_block_or_allow_buffer_reuse() {
        let state = UsbReportState::new();
        assert!(state.is_idle());
        assert!(state.start());
        for _ in 0..120 {
            assert_eq!(state.take_result(), None);
            assert!(!state.start());
        }
        state.complete(8);
        assert!(!state.start());
        assert_eq!(state.take_result(), Some(8));
        assert_eq!(state.take_result(), None);
        assert!(!state.start());
        state.release();
        assert!(state.start());
    }

    #[test]
    fn immediate_completion_and_errors_are_consumed_once() {
        let state = UsbReportState::new();
        for result in [8, -6, 0] {
            assert!(state.start());
            state.complete(result);
            assert_eq!(state.take_result(), Some(result));
            assert_eq!(state.take_result(), None);
            state.release();
        }
    }

    #[test]
    fn completion_cannot_overwrite_idle_or_a_ready_result() {
        let state = UsbReportState::new();
        state.complete(-5);
        assert_eq!(state.take_result(), None);
        assert!(state.start());
        state.complete(8);
        state.complete(-5);
        assert_eq!(state.take_result(), Some(8));
        state.release();
        assert_eq!(state.take_result(), None);
    }

    #[test]
    fn bus_owner_is_exclusive_until_retirement_is_released() {
        let ownership = UsbBusOwnership::new();
        assert!(!ownership.try_acquire(0));
        assert!(ownership.try_acquire(11));
        assert!(!ownership.try_acquire(12));
        assert!(!ownership.begin_retirement(12));
        assert!(ownership.begin_retirement(11));
        assert!(ownership.is_retiring());
        assert!(!ownership.retirement_ready());
        assert!(!ownership.try_acquire(12));
        assert!(ownership.finish_retirement(11));
        assert!(ownership.retirement_ready());
        assert!(!ownership.release(12));
        assert!(!ownership.release_when_drained(11, false, true));
        assert!(!ownership.release_when_drained(11, true, false));
        assert_eq!(ownership.owner(), 11);
        assert!(ownership.release_when_drained(11, true, true));
        assert_eq!(ownership.owner(), 0);
        assert!(!ownership.is_retiring());
        assert!(ownership.try_acquire(12));
    }

    #[test]
    fn ownership_stays_reserved_while_retirement_markers_are_cleared() {
        let ownership = UsbBusOwnership::new();
        assert!(ownership.try_acquire(21));
        assert!(ownership.begin_retirement(21));
        assert!(ownership.finish_retirement(21));

        assert!(ownership.begin_release(21));
        assert_eq!(ownership.owner(), RELEASING);
        assert!(!ownership.try_acquire(22));
        assert!(ownership.is_retiring());

        ownership.finish_release();
        assert_eq!(ownership.owner(), 0);
        assert!(!ownership.is_retiring());
        assert!(!ownership.retirement_ready());
        assert!(ownership.try_acquire(22));
    }

    #[test]
    fn only_one_retirement_worker_can_progress_at_a_time() {
        let worker = UsbRetirementWorker::new();
        let first = worker.try_lock().expect("first worker owns guard");
        assert!(worker.try_lock().is_none());
        drop(first);
        assert!(worker.try_lock().is_some());
    }

    #[test]
    fn open_descriptor_keeps_device_id_owned_after_disconnect() {
        let opened = UsbHotplugIdentity {
            device_id: 77,
            vid: 1,
            pid: 2,
            token: 4,
        };
        assert!(usb_device_id_is_owned(
            4,
            opened,
            UsbHotplugIdentity { token: 5, ..opened }
        ));
        assert!(!usb_device_id_is_owned(-1, opened, opened));
        assert!(!usb_device_id_is_owned(
            4,
            opened,
            UsbHotplugIdentity {
                device_id: 78,
                ..opened
            },
        ));
    }

    #[test]
    fn oh0_ownership_does_not_block_a_different_legacy_hid_model() {
        let opened = UsbHotplugIdentity {
            device_id: 0,
            vid: 0x1234,
            pid: 0x5678,
            token: 0,
        };
        assert!(usb_device_id_is_owned(4, opened, opened));
        assert!(!usb_device_id_is_owned(-1, opened, opened));
        assert!(!usb_device_id_is_owned(
            4,
            opened,
            UsbHotplugIdentity {
                pid: 0x9012,
                ..opened
            },
        ));
        assert!(!usb_device_id_is_owned(
            4,
            opened,
            UsbHotplugIdentity {
                vid: 0x4321,
                ..opened
            },
        ));
    }
}

/// Sample identity used to reject stale open completions.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct UsbHotplugIdentity {
    pub device_id: i32,
    pub vid: u16,
    pub pid: u16,
    pub token: u32,
}

/// Main-thread gate for one worker operation. Pausing blocks new opens and
/// adoption of completed probes, never the retirement of a real handle.
pub(crate) struct UsbHotplugGate {
    pending: bool,
    paused: bool,
}

impl UsbHotplugGate {
    pub(crate) const fn new() -> Self {
        Self {
            pending: false,
            paused: false,
        }
    }
    pub(crate) fn is_idle(&self) -> bool {
        !self.pending
    }
    pub(crate) fn allows_open(&self) -> bool {
        !self.paused
    }
    pub(crate) fn reserve(&mut self) {
        debug_assert!(!self.pending);
        self.pending = true;
    }
    pub(crate) fn complete(&mut self) {
        self.pending = false;
    }
    pub(crate) fn pause(&mut self, pause: bool) {
        self.paused = pause;
    }
    pub(crate) fn adopt_open(
        &self,
        enabled: bool,
        opened: UsbHotplugIdentity,
        mut latest: impl Iterator<Item = UsbHotplugIdentity>,
    ) -> bool {
        enabled && self.allows_open() && latest.any(|entry| entry == opened)
    }
}

#[cfg(test)]
mod hotplug_tests {
    use super::*;

    const DEVICE: UsbHotplugIdentity = UsbHotplugIdentity {
        device_id: 42,
        vid: 1,
        pid: 2,
        token: 3,
    };

    #[test]
    fn stale_probe_is_not_adopted_after_unplug_or_reuse() {
        let gate = UsbHotplugGate::new();
        assert!(gate.adopt_open(true, DEVICE, [DEVICE].into_iter()));
        assert!(!gate.adopt_open(true, DEVICE, [].into_iter()));
        let replacement = UsbHotplugIdentity { token: 4, ..DEVICE };
        assert!(!gate.adopt_open(true, DEVICE, [replacement].into_iter()));
        assert!(!gate.adopt_open(false, DEVICE, [DEVICE].into_iter()));
    }

    #[test]
    fn handoff_waits_for_the_worker_and_rejects_late_open() {
        let mut gate = UsbHotplugGate::new();
        gate.reserve();
        gate.pause(true);
        assert!(!gate.is_idle());
        assert!(!gate.allows_open());
        gate.complete();
        assert!(gate.is_idle());
        assert!(!gate.adopt_open(true, DEVICE, [DEVICE].into_iter()));
        gate.reserve(); // A pending close still keeps handoff busy.
        assert!(!gate.is_idle());
        gate.complete();
        gate.pause(false);
        assert!(gate.is_idle() && gate.allows_open());
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;

    #[test]
    fn cancellation_waits_for_output_and_still_needs_read_completion() {
        let read = UsbReportState::new();
        let write = UsbReportState::new();
        let mut cancel = UsbReadCancellation::new();
        assert!(read.start());
        assert!(write.start());
        assert_eq!(
            cancel.request(&read, &write, || panic!("output pending")),
            None
        );
        write.complete(4);
        assert_eq!(write.take_result(), Some(4));
        write.release();

        assert_eq!(cancel.request(&read, &write, || 0), Some(0));
        assert!(!write.is_idle());
        write.complete(0);
        let completion = write.take_result().unwrap();
        assert!(cancel.complete(completion));
        write.release();
        assert!(
            !read.is_idle(),
            "cancel acknowledgment is not read completion"
        );
        assert_eq!(
            cancel.request(&read, &write, || panic!("already cancelled")),
            None
        );
        read.complete(-1);
        assert_eq!(read.take_result(), Some(-1));
        read.release();
        assert!(read.is_idle() && write.is_idle());
    }

    #[test]
    fn cancellation_failures_allow_retry_without_releasing_the_read() {
        let read = UsbReportState::new();
        let write = UsbReportState::new();
        let mut cancel = UsbReadCancellation::new();
        assert!(read.start());
        assert_eq!(cancel.request(&read, &write, || -6), Some(-6));
        assert!(write.is_idle());
        assert!(!read.is_idle());
        assert_eq!(cancel.request(&read, &write, || 0), Some(0));
        write.complete(-6);
        assert!(cancel.complete(write.take_result().unwrap()));
        write.release();
        assert!(!read.is_idle());
        assert_eq!(cancel.request(&read, &write, || 0), Some(0));
    }
}
