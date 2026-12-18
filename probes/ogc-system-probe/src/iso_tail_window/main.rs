#![cfg_attr(target_arch = "powerpc", no_std)]
#![cfg_attr(target_arch = "powerpc", no_main)]

#[cfg(not(target_arch = "powerpc"))]
fn main() {}

#[cfg(target_arch = "powerpc")]
#[path = "../iso_tail_fixture.rs"]
mod iso_tail_fixture;

#[cfg(target_arch = "powerpc")]
#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[cfg(target_arch = "powerpc")]
#[repr(align(32))]
struct Heap([u8; 64 * 1024]);

#[cfg(target_arch = "powerpc")]
static mut HEAP: Heap = Heap([0; 64 * 1024]);

#[cfg(target_arch = "powerpc")]
#[unsafe(no_mangle)]
pub extern "C" fn main(_argc: i32, _argv: *mut *mut u8) -> i32 {
    if ogc_system::init_checked().is_err() {
        return 31;
    }
    // SAFETY: dedicated static fixture-only heap, initialized once in main.
    if unsafe { ALLOC.initialize_region(core::ptr::addr_of_mut!(HEAP).cast(), 64 * 1024) }.is_err()
    {
        return 32;
    }
    let result = iso_tail_fixture::run();
    ogc_system::report(format_args!(
        "ISO_TAIL_WINDOW mounted={} labelled={} cleared={} read_be={} out_of_volume={} pass={}\n",
        u8::from(result.mounted),
        u8::from(result.labelled),
        u8::from(result.cleared),
        u8::from(result.read_be),
        u8::from(result.out_of_volume),
        u8::from(result.passed()),
    ));
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(target_arch = "powerpc")]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("ISO_TAIL_WINDOW_PANIC {info}\n"));
    loop {
        core::hint::spin_loop();
    }
}
