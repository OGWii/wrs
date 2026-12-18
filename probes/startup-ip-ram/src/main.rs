//! Standalone Wii probe using the system probe's pure startup checks.
#![cfg_attr(target_arch = "powerpc", no_std)]
#![cfg_attr(target_arch = "powerpc", no_main)]

#[cfg(not(target_arch = "powerpc"))]
fn main() {}

#[cfg(target_arch = "powerpc")]
#[path = "../../ogc-system-probe/src/startup_ip_probe.rs"]
mod startup_ip_probe;

#[cfg(target_arch = "powerpc")]
mod wii {
    use super::startup_ip_probe;
    extern crate ogc_sys;

    const COMPLETE: u32 = 0x5354_4152; // STAR
    const PANICKED: u32 = 0x5041_4e49; // PANI

    #[used]
    #[unsafe(no_mangle)]
    static mut STARTUP_RESULT: [u32; 11] = [0; 11];

    #[unsafe(no_mangle)]
    extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
        let (reply, starts, queries, waits) = startup_ip_probe::dhcp_retry();
        let address = reply.unwrap_or_default() as u32;
        let [local, ios, transport, exhausted, zero_queries, zero_waits] =
            startup_ip_probe::timeout_observation(core::hint::black_box(-76));
        finish([
            COMPLETE,
            address,
            starts,
            queries,
            waits,
            local,
            ios,
            transport,
            exhausted,
            zero_queries,
            zero_waits,
        ])
    }

    fn finish(words: [u32; 11]) -> ! {
        // SAFETY: The entry thread is the only writer; host reads at completion.
        unsafe { core::ptr::write_volatile(&raw mut STARTUP_RESULT, words) };
        startup_probe_complete()
    }

    #[inline(never)]
    #[unsafe(no_mangle)]
    extern "C" fn startup_probe_complete() -> ! {
        loop {
            core::hint::spin_loop();
        }
    }

    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
        let mut words = [0; 11];
        words[0] = PANICKED;
        finish(words)
    }
}
