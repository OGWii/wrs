#![cfg_attr(target_arch = "powerpc", no_std)]
#![cfg_attr(target_arch = "powerpc", no_main)]

#[cfg(not(target_arch = "powerpc"))]
fn main() {}

#[cfg(target_arch = "powerpc")]
#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[cfg(target_arch = "powerpc")]
#[unsafe(export_name = "main")]
pub extern "C" fn keyboard_led_owner_main(_: i32, _: *mut *mut u8) -> i32 {
    let mask = wiikeyboard_sys::dolphin_keyboard_led_owner_probe();
    for (i, name) in [
        "set_failure_next_toggle",
        "toggle_failure_other_leds",
        "clear_failure_next_toggle",
        "negative_status_mapping",
        "absent_owner_no_request",
        "flash_clear_failure_keeps_desired_off",
        "fresh_owner_zero",
    ]
    .into_iter()
    .enumerate()
    {
        ogc_system::report(format_args!(
            "KEYBOARD_LED_OWNER {name}={}\n",
            mask & (1 << i) != 0
        ));
    }
    ogc_system::report(format_args!("KEYBOARD_LED_OWNER_RESULT mask={mask:x}\n"));
    i32::from(mask != 0x7f)
}

#[cfg(target_arch = "powerpc")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
