#![cfg_attr(target_arch = "powerpc", no_std)]
#![cfg_attr(target_arch = "powerpc", no_main)]

#[cfg(not(target_arch = "powerpc"))]
fn main() {}

#[cfg(target_arch = "powerpc")]
#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[cfg(target_arch = "powerpc")]
const HEAP_SIZE: usize = 64 * 1024;

#[cfg(target_arch = "powerpc")]
static mut HEAP: [u8; HEAP_SIZE] = [0; HEAP_SIZE];

#[cfg(target_arch = "powerpc")]
#[unsafe(export_name = "main")]
pub extern "C" fn private_english_map_guest(_: i32, _: *mut *mut u8) -> i32 {
    let region = core::ptr::addr_of_mut!(HEAP).cast();
    if unsafe { ALLOC.initialize_region(region, HEAP_SIZE) }.is_err() {
        ogc_system::report(format_args!("ENGLISH_MAP_PROVIDER_HEAP failed\n"));
        return 1;
    }
    // SAFETY: This guest starts no device workers, opens no real device or
    // mounted file, and exclusively owns its process-local fake device table.
    let (selected, ordered, projected) =
        unsafe { wiikeyboard_sys::dolphin_keyboard_configured_map_provider_probe() };
    ogc_system::report(format_args!(
        "ENGLISH_MAP_PROVIDER_RESULT selected={selected:04x} ordered={ordered:04x} projected={projected:04x}\n"
    ));
    i32::from((selected, ordered, projected) != (0x7fff, 0x7fff, 0x7fff))
}

#[cfg(target_arch = "powerpc")]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("ENGLISH_MAP_PROVIDER_PANIC {info}\n"));
    loop {
        core::hint::spin_loop();
    }
}
