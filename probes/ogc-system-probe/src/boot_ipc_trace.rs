//! Bound startup output while keeping each configuration request visible.

use core::sync::atomic::{AtomicU32, Ordering};

pub(crate) struct BootIpcTrace {
    stage: AtomicU32,
    seen: AtomicU32,
}

impl BootIpcTrace {
    pub(crate) const fn new() -> Self {
        Self {
            stage: AtomicU32::new(0),
            seen: AtomicU32::new(0),
        }
    }

    pub(crate) fn begin_stage(&self, stage: u32) {
        self.stage.store(stage, Ordering::Release);
        self.seen.store(0, Ordering::Release);
    }

    pub(crate) fn configuration(&self) -> bool {
        self.stage.load(Ordering::Acquire) == 5
    }

    pub(crate) fn begin_request(&self) {
        if self.configuration() {
            self.seen.store(0, Ordering::Release);
        }
    }

    pub(crate) fn first(&self, bit: u32) -> bool {
        self.seen.fetch_or(bit, Ordering::AcqRel) & bit == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_configuration_request_reports_its_own_wait() {
        let trace = BootIpcTrace::new();
        trace.begin_stage(5);
        assert!(trace.configuration());
        for _ in 0..6 {
            trace.begin_request();
            assert!(trace.first(1 << 1), "request marker was hidden");
            assert!(trace.first(1 << 5), "wait marker was hidden");
            assert!(!trace.first(1 << 5), "polling output must stay bounded");
        }
    }

    #[test]
    fn other_stages_keep_one_message_per_stage() {
        let trace = BootIpcTrace::new();
        trace.begin_stage(4);
        assert!(!trace.configuration());
        trace.begin_request();
        assert!(trace.first(1 << 1));
        trace.begin_request();
        assert!(!trace.first(1 << 1));
        trace.begin_stage(6);
        assert!(!trace.configuration());
        assert!(trace.first(1 << 1));
    }
}
