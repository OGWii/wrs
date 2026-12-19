#![no_std]
#![no_main]

use ansnd::Output;
use ansnd::dsp::ParameterBlock;
use ansnd::dsp::runtime::{self, Fault};
use core::sync::atomic::{AtomicU32, Ordering};
use ogc_lwp_sys::{TICKS_PER_SECOND, now_ticks};
extern crate ogc_sys;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

static CONTROL_VOICES: AtomicU32 = AtomicU32::new(0);
static CONTROL_AUDIO: AtomicU32 = AtomicU32::new(0);
static DEFAULT_VOICES: AtomicU32 = AtomicU32::new(0);
static REGISTERED_AUDIO: AtomicU32 = AtomicU32::new(0);

#[used]
#[unsafe(no_mangle)]
static mut STARTUP_RESULT: [u32; 23] = [0; 23];

fn control_voices(_: &mut [ParameterBlock; 48]) {
    CONTROL_VOICES.fetch_add(1, Ordering::Release);
}
fn control_audio(_: &mut [u8; 960]) {
    CONTROL_AUDIO.fetch_add(1, Ordering::Release);
}
fn default_voices(_: &mut [ParameterBlock; 48]) {
    DEFAULT_VOICES.fetch_add(1, Ordering::Release);
}
fn registered_audio(_: &mut [u8; 960]) {
    REGISTERED_AUDIO.fetch_add(1, Ordering::Release);
}

fn status(value: Result<(), Fault>) -> u32 {
    match value {
        Ok(()) => 1,
        Err(Fault::UnsupportedRate) => 2,
        Err(Fault::Busy) => 3,
        Err(Fault::NotReady) => 4,
        Err(Fault::MailTimeout) => 5,
        Err(Fault::Layout) => 6,
        Err(Fault::Rejected) => 7,
        Err(_) => u32::MAX,
    }
}

fn wait(mut ready: impl FnMut() -> bool) -> bool {
    let start = now_ticks();
    loop {
        if ready() {
            return true;
        }
        if now_ticks().wrapping_sub(start) >= TICKS_PER_SECOND {
            return false;
        }
        core::hint::spin_loop();
    }
}

fn dma_off() -> u32 {
    u32::from(ogc_audio::get_dma_enable_flag() == 0)
}

fn probe_default() -> [u32; 23] {
    let mut report = [0; 23];
    if !cfg!(gamecube) || ogc_system::init_checked().is_err() {
        return report;
    }
    report[0] = 0x4144_4546;
    // SAFETY: This is the only normal-thread owner. IRQ callbacks only touch
    // static atomics; initialized unused voice blocks are never modified.
    unsafe {
        report[1] = u32::from(runtime::register_audio_callback(Some(registered_audio)).is_none());
        report[2] = status(runtime::attach(
            Output::GameCube32,
            control_voices,
            Some(control_audio),
        ));
        if report[2] != 1 {
            return report;
        }
        report[3] = u32::from(ogc_audio::get_dsp_sample_rate() == ogc_audio::AI_SAMPLERATE_32KHZ);
        report[4] = u32::from(wait(|| runtime::start_dma().is_ok()));
        report[5] = u32::from(wait(|| {
            CONTROL_VOICES.load(Ordering::Acquire) >= 4
                && CONTROL_AUDIO.load(Ordering::Acquire) >= 4
        }));
        report[6] = REGISTERED_AUDIO.load(Ordering::Acquire);
        report[7] = u32::from(wait(|| runtime::retire().is_ok()));
        if report[7] == 0 {
            return report;
        }
        report[8] = u32::from(ogc_audio::get_dsp_sample_rate() == ogc_audio::AI_SAMPLERATE_32KHZ);
        report[9] = dma_off();
        let voice_count = CONTROL_VOICES.load(Ordering::Acquire);
        let audio_count = CONTROL_AUDIO.load(Ordering::Acquire);
        report[10] = status(runtime::attach_default(default_voices));
        if report[10] != 1 {
            return report;
        }
        report[11] = u32::from(ogc_audio::get_dsp_sample_rate() == ogc_audio::AI_SAMPLERATE_48KHZ);
        report[12] = dma_off();
        report[13] = REGISTERED_AUDIO.load(Ordering::Acquire);
        report[14] = u32::from(matches!(
            runtime::active_voice_count(),
            Err(Fault::NotReady)
        ));
        report[15] = u32::from(wait(|| runtime::start_dma().is_ok()));
        report[16] = u32::from(wait(|| {
            DEFAULT_VOICES.load(Ordering::Acquire) >= 4
                && REGISTERED_AUDIO.load(Ordering::Acquire) >= 4
        }));
        report[17] = u32::from(wait(|| runtime::active_voice_count() == Ok(0)));
        report[18] = u32::from(
            CONTROL_VOICES.load(Ordering::Acquire) == voice_count
                && CONTROL_AUDIO.load(Ordering::Acquire) == audio_count,
        );
        report[19] = u32::from(wait(|| runtime::retire().is_ok()));
        if report[19] == 0 {
            return report;
        }
        report[20] = dma_off();
        report[21] = u32::from(matches!(
            runtime::active_voice_count(),
            Err(Fault::NotReady)
        ));
        report[22] = u32::from(runtime::register_audio_callback(None).is_some());
    }
    report
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    finish(probe_default())
}

fn finish(report: [u32; 23]) -> ! {
    // SAFETY: Main is the only writer; the debugger reads at the completion stop.
    unsafe { core::ptr::write_volatile(&raw mut STARTUP_RESULT, report) };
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
    let mut failed = [0; 23];
    failed[0] = 0x5041_4e49;
    finish(failed)
}
