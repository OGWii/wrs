#![cfg_attr(target_arch = "powerpc", no_std)]
#![cfg_attr(target_arch = "powerpc", no_main)]

#[cfg(not(target_arch = "powerpc"))]
fn main() {}

#[cfg(target_arch = "powerpc")]
#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[cfg(target_arch = "powerpc")]
#[unsafe(export_name = "main")]
pub extern "C" fn keyboard_open_result_main(_: i32, _: *mut *mut u8) -> i32 {
    let mask = wiikeyboard_sys::dolphin_keyboard_open_result_probe();
    for (i, name) in [
        "negative_mapped_typed_preserved",
        "empty_success_unchanged",
        "nonempty_count_unchanged",
        "nonnegative_anomaly_unchanged",
    ]
    .into_iter()
    .enumerate()
    {
        ogc_system::report(format_args!(
            "KEYBOARD_OPEN_RESULT {name}={}\n",
            mask & (1 << i) != 0
        ));
    }
    ogc_system::report(format_args!("KEYBOARD_OPEN_RESULT mask={mask:x}\n"));
    i32::from(mask != 0xf)
}

#[cfg(target_arch = "powerpc")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
