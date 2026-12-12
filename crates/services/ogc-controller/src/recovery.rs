//! Bound automatic retries. A manual retry remains available after exhaustion.
use ogc_bt_sync::HostStage;

pub(crate) struct AdapterRecovery {
    failed_frames: u16,
    ready_frames: u16,
    attempts: u8,
}

impl AdapterRecovery {
    pub(crate) const fn new() -> Self {
        Self {
            failed_frames: 0,
            ready_frames: 0,
            attempts: 0,
        }
    }

    pub(crate) fn retry_due(&mut self, stage: HostStage) -> bool {
        if stage == HostStage::Ready {
            self.ready_frames = self.ready_frames.saturating_add(1);
            if self.ready_frames >= 300 {
                self.attempts = 0;
            }
        } else {
            self.ready_frames = 0;
        }
        if stage != HostStage::Failed || self.attempts >= 3 {
            self.failed_frames = 0;
            return false;
        }
        self.failed_frames += 1;
        if self.failed_frames < (60 << self.attempts) {
            return false;
        }
        self.failed_frames = 0;
        self.attempts += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HostStage::*;

    #[test]
    fn retries_are_bounded_until_stable_operation() {
        let mut recovery = AdapterRecovery::new();
        for delay in [60, 120, 240] {
            for _ in 1..delay {
                assert!(!recovery.retry_due(Failed));
            }
            assert!(recovery.retry_due(Failed));
            assert!(!recovery.retry_due(AdapterOpen));
            assert!(!recovery.retry_due(Ready));
        }
        for _ in 0..600 {
            assert!(!recovery.retry_due(Failed));
        }
        for _ in 0..300 {
            assert!(!recovery.retry_due(Ready));
        }
        assert!((0..60).any(|_| recovery.retry_due(Failed)));
    }

    #[test]
    fn shutdown_and_startup_never_trigger_retry() {
        let mut recovery = AdapterRecovery::new();
        for stage in [Disabled, AdapterOpen, Reset, Ready, Closing] {
            for _ in 0..59 {
                assert!(!recovery.retry_due(Failed));
            }
            assert!(!recovery.retry_due(stage));
        }
    }
}
