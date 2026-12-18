#![no_std]
#![no_main]

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    ogc_system::init();
    let mask = ogc_si_sys::si_diagnostic_polling_table();
    for (bit, label) in ["empty", "sparse", "full", "hole", "last"]
        .into_iter()
        .enumerate()
    {
        let passed = mask & (1 << bit) != 0;
        ogc_system::report(format_args!("SI_POLLING_TABLE {label}={passed}\n"));
    }
    ogc_system::report(format_args!("SI_POLLING_TABLE_RESULT mask={mask:02x}\n"));
    i32::from(mask != 0x1f)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("SI_POLLING_TABLE_PANIC {info}\n"));
    loop {
        core::hint::spin_loop()
    }
}
