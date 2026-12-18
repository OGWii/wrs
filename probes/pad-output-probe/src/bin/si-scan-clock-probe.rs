#![no_std]
#![no_main]
#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();
#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mask = ogc_si_sys::si_diagnostic_completion_scan_clock();
    for (i, name) in [
        "matures_during_scan",
        "snapshot_fallback",
        "exact_and_first",
        "empty_untouched",
    ]
    .into_iter()
    .enumerate()
    {
        ogc_system::report(format_args!(
            "SI_SCAN_CLOCK {name}={}\n",
            mask & (1 << i) != 0
        ));
    }
    ogc_system::report(format_args!("SI_SCAN_CLOCK_RESULT mask={mask:x}\n"));
    let type_mask = ogc_si_sys::si_diagnostic_type_clock();
    for (i, name) in [
        "fresh_polled_stamp",
        "younger_than_fifty_no_probe",
        "seventy_five_accepted",
        "seventy_five_refused",
        "initial_no_response_idle",
        "initial_no_response_polled",
        "cache_restored",
    ]
    .into_iter()
    .enumerate()
    {
        ogc_system::report(format_args!(
            "SI_TYPE_CLOCK {name}={}\n",
            type_mask & (1 << i) != 0
        ));
    }
    ogc_system::report(format_args!("SI_TYPE_CLOCK_RESULT mask={type_mask:x}\n"));
    let start = ogc_si_sys::si_diagnostic_initial_type_owners();
    for (i, name) in [
        "young_refused_stays_busy",
        "young_refused_no_extra_request",
        "young_accepted_stays_busy",
        "young_accepted_no_extra_request",
        "mature_refused_stays_busy",
        "mature_refused_no_extra_request",
        "mature_accepted_stays_busy",
        "mature_accepted_no_extra_request",
        "cache_restored",
        "platform_threshold",
    ]
    .into_iter()
    .enumerate()
    {
        ogc_system::report(format_args!(
            "SI_INIT_OWNER {name}={}\n",
            start & (1 << i) != 0
        ));
    }
    ogc_system::report(format_args!("SI_INIT_OWNER_RESULT mask={start:x}\n"));
    i32::from(mask != 0xf || type_mask != 0x7f || start != 0x3ff)
}
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("SI_SCAN_CLOCK_PANIC {info}\n"));
    loop {
        core::hint::spin_loop();
    }
}
