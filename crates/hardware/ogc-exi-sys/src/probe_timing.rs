#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insertion_waits_300_ms_and_reset_leaves_300_ns() {
        for (hz, delay, remaining) in [(40_500_000, 12_150_000, 12), (60_750_000, 18_225_000, 18)] {
            assert!(!probe_debounce_elapsed(100, 100 + delay - 1, hz));
            assert!(probe_debounce_elapsed(100, 100 + delay, hz));
            let start = reset_probe_timestamp(100, hz);
            assert!(!probe_debounce_elapsed(start, 100 + remaining - 1, hz));
            assert!(probe_debounce_elapsed(start, 100 + remaining, hz));
        }
        assert_eq!(reset_probe_timestamp(0, 60_750_000), 0);
        assert_eq!(reset_probe_timestamp(18_224_982, 60_750_000), 1);
        assert!(!probe_debounce_elapsed(
            u64::MAX - 10,
            18_224_988,
            60_750_000
        ));
        assert!(probe_debounce_elapsed(
            u64::MAX - 10,
            18_224_989,
            60_750_000
        ));
    }
}
pub(super) const fn probe_debounce_ticks(hz: u64) -> u64 {
    hz * 300 / 1_000
}

pub(super) const fn probe_debounce_elapsed(start: u64, now: u64, hz: u64) -> bool {
    (now.wrapping_sub(start) as i64) >= probe_debounce_ticks(hz) as i64
}

pub(super) const fn reset_probe_timestamp(start: u64, hz: u64) -> u64 {
    if start == 0 {
        return 0;
    }
    let offset = probe_debounce_ticks(hz) - hz * 300 / 1_000_000_000;
    if start == offset {
        1
    } else {
        start.wrapping_sub(offset)
    }
}
