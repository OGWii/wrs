//! DSP request completion state shared by the production callbacks and tests.

// Reduce 1_000_000 / the platform timebase frequency before multiplication,
// as libogc PPCMulDiv does. The reduction determines where a u64 wraps.
const TICK_SCALE: u64 = if cfg!(gamecube) { 2 } else { 4 };
const TICK_DIVISOR: u64 = ogc_lwp_driver::NOMINAL_TIMEBASE_HZ / (1_000_000 / TICK_SCALE);

#[derive(Clone, Copy)]
pub(super) struct ProcessCycle {
    ready: bool,
    started: Option<u64>,
    output_requested: bool,
    elapsed: u64,
}

impl ProcessCycle {
    pub const fn new() -> Self {
        Self {
            ready: false,
            started: None,
            output_requested: false,
            elapsed: 0,
        }
    }

    pub fn task_ready(&mut self) {
        self.ready = true;
    }
    pub fn is_ready(&self) -> bool {
        self.ready
    }
    pub fn is_active(&self) -> bool {
        self.started.is_some()
    }
    pub fn output_requested(&self) -> bool {
        self.output_requested
    }

    pub fn begin(&mut self, now: u64) -> bool {
        if !self.ready || self.started.is_some() {
            return false;
        }
        self.ready = false;
        self.elapsed = 0;
        self.started = Some(now);
        true
    }

    pub fn request_output(&mut self) {
        self.output_requested = true;
    }

    pub fn complete(&mut self, now: u64) -> bool {
        if !self.output_requested {
            return false;
        }
        let Some(started) = self.started.take() else {
            return false;
        };
        self.elapsed = now.wrapping_sub(started);
        self.output_requested = false;
        self.ready = true;
        true
    }

    pub fn task_done(&mut self) {
        self.ready = false;
        self.started = None;
        self.output_requested = false;
    }

    pub fn idle(&mut self) {
        self.elapsed = 0;
    }

    pub fn process_time(&self) -> u32 {
        self.microseconds() as u32
    }

    pub fn process_usage(&self) -> f32 {
        // AESND_GetDSPProcessUsage uses the full u64 result and multiplies
        // before converting to f32. Do not reuse the narrowed time getter.
        self.microseconds().wrapping_mul(100) as f32 / 2000.0
    }

    fn microseconds(&self) -> u64 {
        self.elapsed.wrapping_mul(TICK_SCALE) / TICK_DIVISOR
    }
}

#[cfg(test)]
#[path = "process_cycle_vectors.rs"]
mod vectors;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_match_pinned_libogc() {
        for vector in vectors::METRICS {
            let mut cycle = ProcessCycle::new();
            cycle.task_ready();
            assert!(cycle.begin(0));
            cycle.request_output();
            assert!(cycle.complete(vector.ticks));
            assert_eq!(cycle.process_time(), vector.time, "ticks={}", vector.ticks);
            assert_eq!(
                cycle.process_usage().to_bits(),
                vector.usage_bits,
                "ticks={}",
                vector.ticks
            );
        }
    }
    #[test]
    fn completion_reports_dsp_interval_only_after_the_output_response() {
        let mut cycle = ProcessCycle::new();
        assert!(!cycle.begin(100));
        cycle.task_ready();
        assert!(cycle.begin(100));
        assert!(!cycle.begin(200));
        assert!(!cycle.complete(300));
        assert_eq!(cycle.process_time(), 0);
        cycle.request_output();
        assert!(cycle.output_requested());
        assert!(cycle.complete(60_850));
        assert!(!cycle.output_requested());
        assert!(cycle.is_ready());
        assert!(!cycle.is_active());
        assert_eq!(
            cycle.process_time(),
            if cfg!(gamecube) { 1_500 } else { 1_000 }
        );
        assert!(!cycle.complete(90_000));
        assert_eq!(
            cycle.process_time(),
            if cfg!(gamecube) { 1_500 } else { 1_000 }
        );
    }
    #[test]
    fn timer_wrap_and_task_shutdown_preserve_completed_metric() {
        let mut cycle = ProcessCycle::new();
        cycle.task_ready();
        assert!(cycle.begin(u64::MAX - 9));
        cycle.request_output();
        assert!(cycle.complete(113));
        assert_eq!(cycle.process_time(), if cfg!(gamecube) { 3 } else { 2 });
        let usage = cycle.process_usage().to_bits();
        cycle.task_done();
        assert!(!cycle.is_ready());
        assert_eq!(cycle.process_time(), if cfg!(gamecube) { 3 } else { 2 });
        assert_eq!(cycle.process_usage().to_bits(), usage);
        cycle.idle();
        assert_eq!(cycle.process_time(), 0);
    }

    #[test]
    fn task_shutdown_discards_active_request_before_next_task() {
        let mut cycle = ProcessCycle::new();
        cycle.task_ready();
        assert!(cycle.begin(100));
        cycle.request_output();
        cycle.task_done();
        assert!(!cycle.is_ready());
        assert!(!cycle.is_active());
        assert!(!cycle.output_requested());
        assert!(!cycle.complete(200));
        assert_eq!(cycle.process_time(), 0);
        cycle.task_ready();
        assert!(cycle.begin(300));
        assert!(!cycle.complete(400));
    }
}
