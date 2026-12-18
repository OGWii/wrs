#![cfg_attr(target_arch = "powerpc", no_std)]
#![cfg_attr(target_arch = "powerpc", no_main)]

#[cfg(not(target_arch = "powerpc"))]
fn main() {}

#[cfg(target_arch = "powerpc")]
#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[cfg(target_arch = "powerpc")]
#[unsafe(export_name = "main")]
pub extern "C" fn keyboard_init_provider_main(_: i32, _: *mut *mut u8) -> i32 {
    let mask = wiikeyboard_sys::dolphin_keyboard_init_provider_probe();
    for (i, name) in [
        "provider_success_admits",
        "shared_allocation_failure_maps_minus_one",
        "injected_negative_statuses_map_minus_one",
        "nonzero_positive_also_maps_minus_one",
    ]
    .into_iter()
    .enumerate()
    {
        ogc_system::report(format_args!(
            "KEYBOARD_INIT_PROVIDER {name}={}\n",
            mask & (1 << i) != 0
        ));
    }
    ogc_system::report(format_args!("KEYBOARD_INIT_PROVIDER mask={mask:x}\n"));
    i32::from(mask != 0xf)
}

#[cfg(target_arch = "powerpc")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
