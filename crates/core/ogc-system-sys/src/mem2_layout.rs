//! Wii application MEM2 arena, bounded by the IOS IPC reservation.

const MEM2_LOW: usize = 0x9000_0000;
const MEM2_END: usize = 0x9400_0000;
const CACHE_LINE: usize = 32;

/// Use the loader's MEM2 arena when present, as libogc does. Never let it
/// run into either the linker-reserved IPC area or an IPC area relocated
/// below it by the boot environment. Return an empty arena on overlap.
pub(super) fn application_arena(
    loader_lo: usize,
    loader_hi: usize,
    loader_ipc_lo: usize,
    linker_ipc_lo: usize,
) -> (usize, usize) {
    let linker_hi = if (MEM2_LOW..MEM2_END).contains(&linker_ipc_lo) {
        linker_ipc_lo
    } else {
        return (MEM2_LOW, MEM2_LOW);
    };
    let reported_hi = |address| {
        if (MEM2_LOW..=MEM2_END).contains(&address) {
            address
        } else {
            linker_hi
        }
    };
    let hi = linker_hi
        .min(reported_hi(loader_hi))
        .min(reported_hi(loader_ipc_lo))
        & !(CACHE_LINE - 1);
    let lo = if (MEM2_LOW..MEM2_END).contains(&loader_lo) {
        (loader_lo + CACHE_LINE - 1) & !(CACHE_LINE - 1)
    } else {
        MEM2_LOW
    };
    (lo.min(hi), hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    const LINKER_IPC: usize = 0x933e_0000;

    #[test]
    fn default_launch_buffers_cannot_overlap_ipc() {
        let (lo, hi) = application_arena(0, 0, 0, LINKER_IPC);
        assert_eq!((lo, hi), (MEM2_LOW, LINKER_IPC));
        // The old raw MEM2 end put this launch buffer above the app arena.
        let len = 4_483_840;
        assert!(MEM2_END - len > LINKER_IPC);
        assert!(hi - len >= lo && hi <= LINKER_IPC);
    }

    #[test]
    fn runtime_ipc_and_loader_limits_can_only_shrink_the_arena() {
        assert_eq!(
            application_arena(0x9000_0801, 0x933a_0001, 0x933c_0000, LINKER_IPC),
            (0x9000_0820, 0x933a_0000)
        );
        assert_eq!(
            application_arena(0, MEM2_END, 0x9320_0021, LINKER_IPC),
            (MEM2_LOW, 0x9320_0020)
        );
        assert_eq!(
            application_arena(0, MEM2_END, 0x933f_0000, LINKER_IPC),
            (MEM2_LOW, LINKER_IPC)
        );
    }

    #[test]
    fn malformed_inputs_do_not_expand_or_overlap_the_reserved_range() {
        assert_eq!(
            application_arena(0x8000_0000, usize::MAX, 0xcc00_0000, LINKER_IPC),
            (MEM2_LOW, LINKER_IPC)
        );
        assert_eq!(
            application_arena(0x9330_0000, 0, 0x9320_0000, LINKER_IPC),
            (0x9320_0000, 0x9320_0000)
        );
        assert_eq!(application_arena(0, 0, 0, MEM2_END), (MEM2_LOW, MEM2_LOW));
    }
}
