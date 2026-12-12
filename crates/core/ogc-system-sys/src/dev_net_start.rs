//! Wait for shared network initialization without taking ownership from another client.

#[cfg(any(not(gamecube), test))]
use core::sync::atomic::AtomicBool;
use core::sync::atomic::{AtomicI32, Ordering};

/// The worker and the loader handoff can race. Keep the first terminal
/// result even when a network call returns after the reporting window.
pub(crate) fn publish_report_result(slot: &AtomicI32, result: i32) -> i32 {
    match slot.compare_exchange(i32::MIN, result, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => result,
        Err(first) => first,
    }
}

/// Called by the exclusive development entry after watchdog arming.
/// An existing runtime can own descriptors. Never mark it as swept.
#[cfg(any(not(gamecube), test))]
pub(crate) fn prepare_reporter_ios(
    owns_wii_startup: bool,
    closed: &AtomicBool,
    sweep: impl FnOnce() -> Result<(), i32>,
) -> Result<(), i32> {
    if owns_wii_startup {
        sweep()?;
        closed.store(true, Ordering::Release);
    }
    Ok(())
}

const NET_INIT_RETRY: i32 = -11;
const NET_INIT_ADMISSION_TIMEOUT_MS: u64 = 10_000;

/// Bound retries after `net_init` reports temporary unavailability. This
/// does not impose a timeout on a synchronous IOS call already in progress.
pub(crate) fn wait_for_report_network(
    mut init: impl FnMut() -> i32,
    now_ms: impl Fn() -> u64,
    mut sleep: impl FnMut(),
) -> i32 {
    let start = now_ms();
    loop {
        let result = init();
        if result != NET_INIT_RETRY {
            return result;
        }
        if now_ms().wrapping_sub(start) < NET_INIT_ADMISSION_TIMEOUT_MS {
            sleep();
        }
        if now_ms().wrapping_sub(start) >= NET_INIT_ADMISSION_TIMEOUT_MS {
            return -110;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn first_report_result_survives_worker_and_handoff_races() {
        for (first, next) in [(0, -110), (-5, -110), (-110, 0), (-110, -5)] {
            let slot = AtomicI32::new(i32::MIN);
            assert_eq!(publish_report_result(&slot, first), first);
            assert_eq!(publish_report_result(&slot, next), first);
            assert_eq!(slot.load(Ordering::Acquire), first);
        }
    }

    #[test]
    fn reporter_owns_only_a_completed_startup_sweep() {
        let closed = AtomicBool::new(false);
        assert_eq!(
            prepare_reporter_ios(false, &closed, || panic!("live IOS")),
            Ok(())
        );
        assert!(!closed.load(Ordering::Acquire));
        assert_eq!(prepare_reporter_ios(true, &closed, || Err(-8)), Err(-8));
        assert!(!closed.load(Ordering::Acquire));
        let result = prepare_reporter_ios(true, &closed, || {
            assert!(!closed.load(Ordering::Acquire));
            Ok(())
        });
        assert_eq!(result, Ok(()));
        assert!(closed.load(Ordering::Acquire));
    }

    #[test]
    fn already_available_does_not_sleep() {
        assert_eq!(wait_for_report_network(|| 0, || 5, || panic!("ready")), 0);
    }

    #[test]
    fn waits_for_the_other_network_initializer() {
        let waits = Cell::new(0);
        assert_eq!(
            wait_for_report_network(
                || if waits.get() == 2 { 0 } else { -11 },
                || waits.get() * 20,
                || waits.set(waits.get() + 1),
            ),
            0
        );
        assert_eq!(waits.get(), 2);
    }

    #[test]
    fn busy_does_not_retry_past_the_deadline() {
        let waits = Cell::new(0);
        let attempts = Cell::new(0);
        assert_eq!(
            wait_for_report_network(
                || {
                    attempts.set(attempts.get() + 1);
                    -11
                },
                || waits.get() * 5_000,
                || waits.set(waits.get() + 1),
            ),
            -110
        );
        assert_eq!(waits.get(), 2);
        assert_eq!(attempts.get(), 2);
    }

    #[test]
    fn does_not_mask_a_terminal_error_after_contention() {
        let waits = Cell::new(0);
        assert_eq!(
            wait_for_report_network(
                || if waits.get() == 0 { -11 } else { -5 },
                || waits.get() * 20,
                || waits.set(waits.get() + 1),
            ),
            -5
        );
        assert_eq!(waits.get(), 1);
    }
}
