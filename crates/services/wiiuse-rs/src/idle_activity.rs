//! Wiiuse inactivity policy: qualifying activity updates the saved baseline.

/// The C thresholds are strict; threshold zero still requires a changed value.
pub fn exceeds_threshold(delta: u32, threshold: i32) -> bool {
    threshold >= 0 && delta > threshold as u32
}

/// A digital input counts only when enabled and changed.
pub fn observed_change(changed: bool, threshold: i32) -> bool {
    changed && threshold >= 0
}

/// Keep the last qualifying sample so individually small movements accumulate.
pub fn refresh_baseline<T>(baseline: &mut T, sample: T, active: bool) -> bool {
    if active {
        *baseline = sample;
    }
    active
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_threshold_equal_and_disabled_inputs_are_idle() {
        assert!(!observed_change(false, 0));
        assert!(!observed_change(true, -1));
        assert!(observed_change(true, 0));
        assert!(!exceeds_threshold(20, 20));
        assert!(!exceeds_threshold(0, 0));
        assert!(!exceeds_threshold(21, -1));
        assert!(exceeds_threshold(21, 20));
    }

    #[test]
    fn gradual_motion_accumulates_since_the_last_active_sample() {
        let mut baseline = 100u32;
        for sample in [100u32, 104, 108, 110] {
            let active = exceeds_threshold(baseline.abs_diff(sample), 10);
            assert!(!refresh_baseline(&mut baseline, sample, active));
        }
        assert_eq!(baseline, 100);
        let active = exceeds_threshold(baseline.abs_diff(111), 10);
        assert!(refresh_baseline(&mut baseline, 111, active));
        assert_eq!(baseline, 111);
    }
}
