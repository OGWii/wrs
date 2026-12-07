//! After a successful IOS scan, leave the driver 100 ms before publishing data.

pub(crate) fn finish_scan(
    result: i32,
    ticks_per_second: u64,
    sleep: impl FnOnce(u64),
    publish: impl FnOnce(),
) -> i32 {
    if result < 0 {
        return result;
    }
    sleep(ticks_per_second.div_ceil(10));
    publish();
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn failed_ios_request_does_not_wait_or_publish() {
        assert_eq!(finish_scan(-6, 60_750_000, |_| panic!(), || panic!()), -6);
    }

    #[test]
    fn successful_scan_waits_at_least_100_ms_before_publishing() {
        let slept = Cell::new(false);
        let published = Cell::new(false);
        assert_eq!(
            finish_scan(
                5,
                60_750_001,
                |ticks| {
                    assert_eq!(ticks, 6_075_001);
                    assert!(!published.get());
                    slept.set(true);
                },
                || {
                    assert!(slept.get());
                    published.set(true);
                },
            ),
            0,
        );
        assert!(published.get());
    }
}
