#![cfg_attr(target_arch = "powerpc", no_std)]
#![cfg_attr(target_arch = "powerpc", no_main)]

#[cfg(target_arch = "powerpc")]
#[unsafe(no_mangle)]
/// # Safety
///
/// The caller must pass the live argument array provided by the libogc loader.
pub unsafe extern "C" fn main(_argc: i32, _argv: *mut *mut u8) -> i32 {
    // SAFETY: libogc calls this exported entrypoint with its live argc/argv.
    unsafe { ogc_system_probe::probe_support::set_agent_arguments(_argc, _argv) };
    ogc_system_probe::run_mii_probe_bin()
}

#[cfg(not(target_arch = "powerpc"))]
fn main() {}

#[cfg(target_arch = "powerpc")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
