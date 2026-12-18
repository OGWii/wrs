use ogc_lwp_driver::NOMINAL_TIMEBASE_HZ;

/// Normalize raw target timebase ticks into the legacy ASND nanosecond unit.
pub(super) fn ticks_to_nanoseconds(ticks: u64) -> u32 {
    ((u128::from(ticks) * 1_000_000_000) / u128::from(NOMINAL_TIMEBASE_HZ)) as u32
}
