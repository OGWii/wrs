#![no_main]
#![no_std]

extern crate ogc_sys;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

use aesnd_sys as snd;
use core::{ffi::c_void, ptr};
use core::sync::atomic::{AtomicU32, Ordering};
use ogc_lwp::sys::now_ticks;

#[repr(align(32))]
struct Input([i16; 4096]);
static INPUT: Input = Input([4096; 4096]);
static CALLS: AtomicU32 = AtomicU32::new(0);

#[used]
#[unsafe(no_mangle)]
static mut STARTUP_RESULT: [u32; 14] = [0; 14];

unsafe extern "C" fn audio(_: *mut c_void, _: u32, _: *mut c_void) {
    CALLS.fetch_add(1, Ordering::Release);
}

fn metrics() -> [u32; 2] {
    [snd::get_dsp_process_time(), snd::get_dsp_process_usage().to_bits()]
}

fn wait(until: impl Fn() -> bool, ticks: u64) -> bool {
    let start = now_ticks();
    loop {
        if until() {
            return true;
        }
        if now_ticks().wrapping_sub(start) >= ticks {
            return false;
        }
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mut report = [0; 14];
    if !cfg!(gamecube) || ogc_system::init_checked().is_err() {
        finish(report);
    }
    report[0] = 0x4145_534e;
    report[1..3].copy_from_slice(&metrics());
    snd::init();
    unsafe { snd::register_audio_callback_with_arg(Some(audio), ptr::null_mut()) };
    let voice = unsafe { snd::allocate_voice_with_arg(None, ptr::null_mut()) };
    if voice.is_null() {
        finish(report);
    }
    unsafe {
        snd::play_voice(voice, snd::VOICE_MONO16, INPUT.0.as_ptr().cast(),
                        (INPUT.0.len() * 2) as u32, snd::VOICE_FREQ48KHZ as f32, 0, 1);
    }
    if !wait(|| CALLS.load(Ordering::Acquire) >= 8 && metrics()[0] != 0, 40_500_000) {
        finish(report);
    }
    snd::pause(1);
    wait(|| false, 2_025_000);
    report[3..5].copy_from_slice(&metrics());
    snd::reset();
    report[5..7].copy_from_slice(&metrics());
    report[7] = u32::from(ogc_audio::get_dma_enable_flag() == 0);
    let irq = ogc_irq_sys::k_irq_disable_all();
    snd::init();
    report[8..10].copy_from_slice(&metrics());
    snd::pause(1);
    let before = CALLS.load(Ordering::Acquire);
    unsafe { snd::register_audio_callback_with_arg(Some(audio), ptr::null_mut()) };
    ogc_irq_sys::k_irq_restore_all(irq);
    report[10] = u32::from(wait(|| CALLS.load(Ordering::Acquire) >= before + 4, 40_500_000));
    report[11] = u32::from(metrics() == report[3..5]);
    snd::pause(0);
    report[12] = u32::from(wait(|| metrics() == [0, 0], 40_500_000));
    snd::reset();
    report[13] = u32::from(ogc_audio::get_dma_enable_flag() == 0);
    finish(report)
}

fn finish(words: [u32; 14]) -> ! {
    unsafe { ptr::write_volatile(&raw mut STARTUP_RESULT, words) };
    startup_probe_complete()
}

#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn startup_probe_complete() -> ! {
    loop { core::hint::spin_loop(); }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    finish([0; 14]);
}
