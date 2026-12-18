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
    i32::from(mask != 0xf)
}
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("SI_SCAN_CLOCK_PANIC {info}\n"));
    loop {
        core::hint::spin_loop();
    }
}
