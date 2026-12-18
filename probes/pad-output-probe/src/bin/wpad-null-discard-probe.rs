#![no_std]
#![no_main]

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    // Do not call ogc_system::init or WPAD_Init. Existing core entry and
    // ordinary report sink suffice for this cold, inert status projection.
    let mask = unsafe { wpad_sys::dolphin_wpad_null_discard_probe() };
    for (i, name) in [
        "cold",
        "disconnected",
        "internal_snapshot",
        "internal_once",
        "external_snapshot",
        "external_once_and_canaries",
        "cold_unregister",
        "unregister_external_registration",
        "unregister_malformed_guards",
        "unregister_retires_unread",
        "unregister_routes_internal_and_preserves_external",
    ]
    .into_iter()
    .enumerate()
    {
        let passed = (mask & (1 << i)) != 0;
        ogc_system::report(format_args!("WPAD_NULL_DISCARD {name}={passed}\n"));
    }
    ogc_system::report(format_args!("WPAD_NULL_DISCARD_RESULT mask={mask:02x}\n"));
    i32::from(mask != 0x7ff)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("WPAD_NULL_DISCARD_PANIC {info}\n"));
    loop {
        core::hint::spin_loop();
    }
}
