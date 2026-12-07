//! Cleanup diagnostics for network initialization's IOS device handles.
use core::sync::atomic::{AtomicI32, AtomicU32, Ordering};
static FAILURES: AtomicU32 = AtomicU32::new(0);
static LAST_ERROR: AtomicI32 = AtomicI32::new(0);

pub fn initialization_close_failures() -> u32 {
    FAILURES.load(Ordering::Acquire)
}
/// Original negative IPC code from the latest failed initialization close.
pub fn last_initialization_close_error() -> i32 {
    LAST_ERROR.load(Ordering::Acquire)
}
fn record(error: i32) {
    LAST_ERROR.store(error, Ordering::Release);
    FAILURES.fetch_add(1, Ordering::AcqRel);
}

/// Keep the first operation failure and record any additional close failure.
pub(crate) fn finish(operation: i32, close: Result<(), i32>) -> i32 {
    match close {
        Ok(()) => operation,
        Err(error) => {
            record(error);
            if operation < 0 { operation } else { error }
        }
    }
}

/// Used only on an already-failed or canceled initialization path.
pub(crate) fn after_failure(close: Result<(), i32>) {
    if let Err(error) = close {
        record(error);
    }
}

/// Match libogc's STACK_ALIGN(32, 32) response slot. A synchronous IOS call
/// borrows only this invocation's output; another caller need not spin while
/// the first descriptor is waiting for its reply.
pub(crate) fn wc24_cleanup<F>(
    open: impl FnOnce() -> Result<F, i32>,
    ioctl: impl FnOnce(&F, &mut [u8; 32]) -> i32,
    close: impl FnOnce(F) -> Result<(), i32>,
) -> i32 {
    #[repr(align(32))]
    struct Response([u8; 32]);

    let fd = match open() {
        Ok(fd) => fd,
        Err(error) => return error,
    };
    let mut output = Response([0; 32]);
    let result = ioctl(&fd, &mut output.0);
    finish(result, close(fd))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wc24_outputs_are_zeroed_aligned_and_disjoint_during_an_overlap() {
        assert_eq!(
            wc24_cleanup(
                || Ok(3),
                |fd, first| {
                    assert_eq!(*fd, 3);
                    assert_eq!(first.as_ptr() as usize % 32, 0);
                    assert_eq!(*first, [0; 32]);
                    first.fill(0xa5);
                    // Start a second call while the first is still inside its ioctl.
                    assert_eq!(
                        wc24_cleanup(
                            || Ok(4),
                            |fd, second| {
                                assert_eq!(*fd, 4);
                                assert_ne!(first.as_ptr(), second.as_ptr());
                                assert_eq!(second.as_ptr() as usize % 32, 0);
                                assert_eq!(*second, [0; 32]);
                                second.fill(0x5a);
                                0
                            },
                            |fd| {
                                assert_eq!(fd, 4);
                                Ok(())
                            }
                        ),
                        0
                    );
                    assert_eq!(*first, [0xa5; 32]);
                    0
                },
                |fd| {
                    assert_eq!(fd, 3);
                    Ok(())
                }
            ),
            0
        );
    }

    #[test]
    fn wc24_closes_after_ioctl_and_preserves_the_first_failure() {
        assert_eq!(
            wc24_cleanup::<()>(
                || Err(-6),
                |_, _| panic!("ioctl after failed open"),
                |_| panic!("close after failed open")
            ),
            -6
        );
        let failures = initialization_close_failures();
        assert_eq!(
            wc24_cleanup(
                || Ok(8),
                |_, _| -7,
                |fd| {
                    assert_eq!(fd, 8);
                    Err(-8)
                }
            ),
            -7
        );
        assert_eq!(last_initialization_close_error(), -8);
        assert_eq!(wc24_cleanup(|| Ok(9), |_, _| 0, |_| Err(-9)), -9);
        assert_eq!(last_initialization_close_error(), -9);
        assert_eq!(initialization_close_failures().wrapping_sub(failures), 2);
    }
}
