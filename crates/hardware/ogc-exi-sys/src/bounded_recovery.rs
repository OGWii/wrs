/// Resolution before allowing another EXI owner to modify chip selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Acquisition {
    Ready,
    WaitForHardware,
    RetireSelection,
}

pub(super) const fn before_acquire(
    abandoned: bool,
    owner_holds_lock: bool,
    hardware_active: bool,
) -> Acquisition {
    match (abandoned, owner_holds_lock, hardware_active) {
        (_, _, true) | (true, true, false) => Acquisition::WaitForHardware,
        (true, false, false) => Acquisition::RetireSelection,
        (false, _, false) => Acquisition::Ready,
    }
}

/// Snapshot one normal unlock callback or all old waiters on a failed port.
/// The caller invokes the drained callbacks after releasing the bus-state lock.
pub(super) fn collect_unlocks<T: Copy, const N: usize>(
    abandoned: bool,
    empty: T,
    mut take_next: impl FnMut() -> Option<T>,
) -> [T; N] {
    let mut output = [empty; N];
    let limit = if abandoned { N } else { N.min(1) };
    for slot in &mut output[..limit] {
        let Some(next) = take_next() else { break };
        *slot = next;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_out_exchange_cannot_be_reused_until_hardware_finishes() {
        assert_eq!(
            before_acquire(true, false, true),
            Acquisition::WaitForHardware
        );
        assert_eq!(
            before_acquire(false, false, true),
            Acquisition::WaitForHardware
        );
        assert_eq!(
            before_acquire(true, true, false),
            Acquisition::WaitForHardware
        );
        assert_eq!(
            before_acquire(true, false, false),
            Acquisition::RetireSelection
        );
        assert_eq!(before_acquire(false, false, false), Acquisition::Ready);
    }
    #[test]
    fn timed_out_owner_releases_all_old_waiters_but_normal_owner_releases_one() {
        let mut normal = [1, 2, 3].into_iter();
        assert_eq!(
            collect_unlocks::<_, 4>(false, 0, || normal.next()),
            [1, 0, 0, 0]
        );
        assert_eq!(normal.next(), Some(2));
        let mut recovery = [1, 2, 3].into_iter();
        assert_eq!(
            collect_unlocks::<_, 4>(true, 0, || recovery.next()),
            [1, 2, 3, 0]
        );
        assert_eq!(recovery.next(), None);
    }
}
