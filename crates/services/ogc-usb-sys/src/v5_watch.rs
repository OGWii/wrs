//! Host lifecycle policy, also exercised directly on a development machine.
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, Ordering};
use ogc_usb_events::EventState;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum UsbV5FailureStage {
    None = 0,
    DeviceChange = 1,
    AttachFinish = 2,
}

pub(crate) struct Lifecycle(AtomicBool);

impl Lifecycle {
    pub(crate) const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    pub(crate) fn enter(&self) -> Option<Owner<'_>> {
        self.0
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| Owner(self))
    }
}

pub(crate) struct Owner<'a>(&'a Lifecycle);
impl Drop for Owner<'_> {
    fn drop(&mut self) {
        self.0.0.store(false, Ordering::Release);
    }
}

pub(crate) fn begin_retry(state: &mut EventState, next: impl FnOnce() -> u32) -> Option<u32> {
    // A pending first snapshot has status zero and still owns its DMA.
    if state.unavailable_status()? >= 0 {
        return None;
    }
    let generation = next();
    state.start(generation);
    Some(generation)
}

/// A notification can call shutdown and start a replacement host. Recheck
/// the generation after notification, under the event lock, before submission.
pub(crate) fn rearm_current(
    state: &EventState,
    generation: u32,
    submit: impl FnOnce() -> i32,
) -> Option<i32> {
    (state.is_ready() && state.generation() == generation).then(submit)
}

/// Each host owns its failure until its own watcher succeeds again.
pub(crate) struct Diagnostics {
    last: AtomicU8,
    stages: [AtomicU8; 2],
    results: [AtomicI32; 2],
}

impl Diagnostics {
    pub(crate) const fn new() -> Self {
        Self {
            last: AtomicU8::new(0),
            stages: [const { AtomicU8::new(0) }; 2],
            results: [const { AtomicI32::new(0) }; 2],
        }
    }
    pub(crate) fn record(&self, host: usize, stage: UsbV5FailureStage, result: i32) {
        self.results[host].store(result, Ordering::Relaxed);
        self.stages[host].store(stage as u8, Ordering::Release);
        self.last.store(host as u8, Ordering::Release);
    }
    pub(crate) fn clear(&self, host: usize) {
        self.stages[host].store(0, Ordering::Release);
    }
    pub(crate) fn latest(&self) -> Option<(UsbV5FailureStage, i32)> {
        let last = self.last.load(Ordering::Acquire) as usize;
        for host in [last, 1 - last] {
            let stage = match self.stages[host].load(Ordering::Acquire) {
                1 => UsbV5FailureStage::DeviceChange,
                2 => UsbV5FailureStage::AttachFinish,
                _ => continue,
            };
            return Some((stage, self.results[host].load(Ordering::Relaxed)));
        }
        None
    }
}

/// One persistent DMA buffer per host. Neither SHUTDOWN nor a close reply
/// substitutes for completion of the request which borrowed this buffer.
pub(crate) struct WatchBuffer {
    pending: AtomicU32,
    close_error: AtomicI32,
}

impl WatchBuffer {
    pub(crate) const fn new() -> Self {
        Self {
            pending: AtomicU32::new(0),
            close_error: AtomicI32::new(0),
        }
    }
    pub(crate) fn claim(&self, generation: u32) -> bool {
        generation != 0
            && self.close_error.load(Ordering::Acquire) == 0
            && self
                .pending
                .compare_exchange(0, generation, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
    }
    pub(crate) fn release(&self, generation: u32) -> bool {
        self.pending
            .compare_exchange(generation, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    pub(crate) fn quarantine(&self, error: i32) {
        self.close_error.store(error, Ordering::Release);
    }
    pub(crate) fn restart_error(&self, busy: i32) -> Option<i32> {
        let error = self.close_error.load(Ordering::Acquire);
        if error < 0 {
            Some(error)
        } else if self.pending.load(Ordering::Acquire) != 0 {
            Some(busy)
        } else {
            None
        }
    }
}

/// Start all hosts before polling any of them, even on partial failure.
pub(crate) fn start_hosts<H: Copy>(hosts: &[H], mut start: impl FnMut(H) -> i32) -> i32 {
    let mut first = 0;
    for &host in hosts {
        let rc = start(host);
        if rc < 0 && first == 0 {
            first = rc;
        }
    }
    first
}

/// Sample both selected hosts before propagating the first error. A failed
/// vendor sample must not stop HID recovery, or expose a partial list.
pub(crate) fn sample_hosts<T>(
    selected: [bool; 2],
    mut sample: impl FnMut(usize) -> Result<T, i32>,
) -> Result<[Option<T>; 2], i32> {
    let [vendor, hid] =
        core::array::from_fn(|index| selected[index].then(|| sample(index)).transpose());
    Ok([vendor?, hid?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ogc_usb_events::{CallbackBatch, EventError};

    #[test]
    fn lifecycle_rejects_overlapping_initialization_and_teardown() {
        let gate = Lifecycle::new();
        let owner = gate.enter().unwrap();
        assert!(gate.enter().is_none());
        drop(owner);
        assert!(gate.enter().is_some());
    }

    #[test]
    fn only_terminal_fault_can_issue_one_replacement_request() {
        let mut state = EventState::new();
        state.start(1);
        let mut removed = CallbackBatch::new();
        let mut changed = CallbackBatch::new();
        assert_eq!(begin_retry(&mut state, || panic!()), None);
        state.apply_snapshot(1, &[-4], &mut removed).unwrap();
        assert_eq!(begin_retry(&mut state, || panic!()), None);
        state.fail(1, -8, &mut removed, &mut changed).unwrap();
        assert_eq!(begin_retry(&mut state, || 2), Some(2));
        assert_eq!(begin_retry(&mut state, || panic!()), None);
        assert_eq!(
            state.apply_snapshot(1, &[-4], &mut removed),
            Err(EventError::StaleGeneration)
        );
        assert!(!state.is_ready());
        state.apply_snapshot(2, &[-9], &mut removed).unwrap();
        assert_eq!(state.snapshot(), &[-9]);
    }

    #[test]
    fn healthy_peer_cannot_erase_watcher_failure() {
        use UsbV5FailureStage::{AttachFinish, DeviceChange};
        let d = Diagnostics::new();
        d.record(0, DeviceChange, -8);
        d.clear(1);
        assert_eq!(d.latest(), Some((DeviceChange, -8)));
        d.record(1, AttachFinish, -12);
        assert_eq!(d.latest(), Some((AttachFinish, -12)));
        d.clear(1);
        assert_eq!(d.latest(), Some((DeviceChange, -8)));
        d.clear(0);
        assert_eq!(d.latest(), None);
    }

    #[test]
    fn stale_completion_cannot_rearm_after_reentrant_restart() {
        let mut state = EventState::new();
        let mut removed = CallbackBatch::new();
        state.start(11);
        state.apply_snapshot(11, &[32], &mut removed).unwrap();
        state.stop_silent(-6);
        assert_eq!(rearm_current(&state, 11, || panic!()), None);
        state.start(12);
        state.apply_snapshot(12, &[33], &mut removed).unwrap();
        assert_eq!(rearm_current(&state, 11, || panic!()), None);
        assert_eq!(rearm_current(&state, 12, || -8), Some(-8));
    }

    #[test]
    fn rejected_retry_keeps_error_until_another_poll() {
        let mut state = EventState::new();
        let mut removed = CallbackBatch::new();
        let mut changed = CallbackBatch::new();
        state.start(5);
        state.fail(5, -12, &mut removed, &mut changed).unwrap();
        let next = begin_retry(&mut state, || 6).unwrap();
        state.fail(next, -8, &mut removed, &mut changed).unwrap();
        assert_eq!(state.unavailable_status(), Some(-8));
        assert_eq!(begin_retry(&mut state, || 7), Some(7));
        assert_eq!(begin_retry(&mut state, || panic!()), None);
    }

    #[test]
    fn old_dma_must_complete_before_restart() {
        let dma = WatchBuffer::new();
        assert!(dma.claim(1));
        assert_eq!(dma.restart_error(-8), Some(-8));
        assert!(!dma.claim(2));
        assert!(dma.release(1));
        assert_eq!(dma.restart_error(-8), None);
        assert!(dma.claim(2));
        assert!(!dma.release(1));
        assert_eq!(dma.restart_error(-8), Some(-8));
        assert!(dma.release(2));
    }

    #[test]
    fn ambiguous_close_denies_reuse_even_after_completion() {
        let dma = WatchBuffer::new();
        assert!(dma.claim(1));
        dma.quarantine(-12);
        assert!(dma.release(1));
        assert_eq!(dma.restart_error(-8), Some(-12));
        assert!(!dma.claim(2));
    }

    #[test]
    fn combined_samples_try_both_and_never_publish_partial_results() {
        let mut calls = [0; 2];
        let result = sample_hosts([true, true], |i| {
            calls[i] += 1;
            Err::<usize, _>([-12, -8][i])
        });
        assert_eq!(result, Err(-12));
        assert_eq!(calls, [1, 1]);
        assert_eq!(sample_hosts([true, true], |i| [Ok(7), Err(-8)][i]), Err(-8));
        assert_eq!(
            sample_hosts([false, true], |i| {
                assert_eq!(i, 1);
                Ok(4)
            }),
            Ok([None, Some(4)])
        );
    }

    #[test]
    fn both_hosts_start_and_first_error_is_preserved() {
        let mut calls = [0; 2];
        let result = start_hosts(&[0usize, 1], |i| {
            calls[i] += 1;
            [-12, -8][i]
        });
        assert_eq!(result, -12);
        assert_eq!(calls, [1, 1]);
        assert_eq!(start_hosts(&[0usize, 1], |i| [0, -8][i]), -8);
        assert_eq!(start_hosts(&[0usize], |i| [0, -8][i]), 0);
    }
}
