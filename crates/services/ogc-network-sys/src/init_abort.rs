/// Request cancellation under the same entry lock used to start initialization.
/// The worker may finish concurrently, but no new initialization can begin
/// before this operation releases the entry lock.
pub(super) fn try_request_init_abort(
    entry: &core::sync::atomic::AtomicBool,
    pending: &core::sync::atomic::AtomicBool,
    abort: &core::sync::atomic::AtomicBool,
) -> Result<bool, i32> {
    use core::sync::atomic::Ordering;
    if entry
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return Err(-16); // EBUSY
    }
    let requested = pending.load(Ordering::Acquire);
    if requested {
        abort.store(true, Ordering::Release);
    }
    entry.store(false, Ordering::Release);
    Ok(requested)
}

#[cfg(test)]
mod nonblocking_init_cancel_tests {
    use super::try_request_init_abort;
    use core::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn abort_never_waits_or_releases_an_initializer_owned_by_someone_else() {
        let entry = AtomicBool::new(true);
        let pending = AtomicBool::new(true);
        let abort = AtomicBool::new(false);
        assert_eq!(try_request_init_abort(&entry, &pending, &abort), Err(-16));
        assert!(entry.load(Ordering::Relaxed));
        assert!(!abort.load(Ordering::Relaxed));

        entry.store(false, Ordering::Relaxed);
        assert_eq!(try_request_init_abort(&entry, &pending, &abort), Ok(true));
        assert!(abort.load(Ordering::Relaxed));
        assert!(pending.load(Ordering::Relaxed));
        assert!(!entry.load(Ordering::Relaxed));

        pending.store(false, Ordering::Relaxed);
        abort.store(false, Ordering::Relaxed);
        assert_eq!(try_request_init_abort(&entry, &pending, &abort), Ok(false));
        assert!(!abort.load(Ordering::Relaxed));
    }
}
