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

static FIRST_VOICES: AtomicU32 = AtomicU32::new(0);
static FIRST_AUDIO: AtomicU32 = AtomicU32::new(0);
static SECOND_VOICES: AtomicU32 = AtomicU32::new(0);
static SECOND_AUDIO: AtomicU32 = AtomicU32::new(0);
static DUP_CALLS: AtomicU32 = AtomicU32::new(0);

#[used]
#[unsafe(no_mangle)]
static mut STARTUP_RESULT: [u32; 27] = [0; 27];

fn first_voices(_: &mut [ParameterBlock; 48]) {
    FIRST_VOICES.fetch_add(1, Ordering::Release);
}
fn first_audio(_: &mut [u8; 960]) {
    FIRST_AUDIO.fetch_add(1, Ordering::Release);
}
fn second_voices(_: &mut [ParameterBlock; 48]) {
    SECOND_VOICES.fetch_add(1, Ordering::Release);
}
fn second_audio(_: &mut [u8; 960]) {
    SECOND_AUDIO.fetch_add(1, Ordering::Release);
}
fn duplicate_voices(_: &mut [ParameterBlock; 48]) {
    DUP_CALLS.fetch_add(1, Ordering::Release);
}
fn duplicate_audio(_: &mut [u8; 960]) {
    DUP_CALLS.fetch_add(1, Ordering::Release);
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

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mut report = [0; 27];
    if !cfg!(gamecube) || ogc_system::init_checked().is_err() {
        finish(report);
    }
    report[0] = 0x4154_5443;
    // SAFETY: This is the sole normal-thread AI/DSP owner. Callbacks only update
    // static atomics and leave the initialized all-unused blocks untouched.
    unsafe {
        report[1] = status(runtime::start_dma());
        report[2] = status(runtime::attach(
            Output::Wii48,
            duplicate_voices,
            Some(duplicate_audio),
        ));
        report[3] = dma_off();
        report[4] = status(runtime::attach(
            Output::GameCube48,
            first_voices,
            Some(first_audio),
        ));
        if report[4] != 1 {
            finish(report);
        }
        report[5] = dma_off();
        report[6] = u32::from(matches!(
            runtime::active_voice_count(),
            Err(Fault::NotReady)
        ));
        report[7] = status(runtime::attach(
            Output::GameCube32,
            duplicate_voices,
            Some(duplicate_audio),
        ));
        report[8] = u32::from(ogc_audio::get_dsp_sample_rate() == ogc_audio::AI_SAMPLERATE_48KHZ);
        report[9] = u32::from(wait(|| runtime::start_dma().is_ok()));
        if report[9] == 0 {
            finish(report);
        }
        report[10] = u32::from(wait(|| {
            FIRST_VOICES.load(Ordering::Acquire) >= 4 && FIRST_AUDIO.load(Ordering::Acquire) >= 4
        }));
        report[11] = DUP_CALLS.load(Ordering::Acquire);
        report[12] = u32::from(wait(|| runtime::active_voice_count() == Ok(0)));
        report[13] = u32::from(wait(|| runtime::retire().is_ok()));
        if report[13] == 0 {
            finish(report);
        }
        report[14] = dma_off();
        report[15] = u32::from(matches!(
            runtime::active_voice_count(),
            Err(Fault::NotReady)
        ));
        let previous_voice = FIRST_VOICES.load(Ordering::Acquire);
        let previous_audio = FIRST_AUDIO.load(Ordering::Acquire);
        report[16] = status(runtime::attach(
            Output::GameCube32,
            second_voices,
            Some(second_audio),
        ));
        if report[16] != 1 {
            finish(report);
        }
        report[17] = u32::from(ogc_audio::get_dsp_sample_rate() == ogc_audio::AI_SAMPLERATE_32KHZ);
        report[18] = dma_off();
        report[19] = u32::from(wait(|| runtime::start_dma().is_ok()));
        report[20] = u32::from(wait(|| {
            SECOND_VOICES.load(Ordering::Acquire) >= 4 && SECOND_AUDIO.load(Ordering::Acquire) >= 4
        }));
        report[21] = u32::from(wait(|| runtime::active_voice_count() == Ok(0)));
        report[22] = u32::from(
            FIRST_VOICES.load(Ordering::Acquire) == previous_voice
                && FIRST_AUDIO.load(Ordering::Acquire) == previous_audio,
        );
        report[23] = DUP_CALLS.load(Ordering::Acquire);
        report[24] = u32::from(wait(|| runtime::retire().is_ok()));
        report[25] = dma_off();
        report[26] = u32::from(matches!(
            runtime::active_voice_count(),
            Err(Fault::NotReady)
        ));
    }
    finish(report)
}

fn finish(report: [u32; 27]) -> ! {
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
    let mut failed = [0; 27];
    failed[0] = 0x5041_4e49;
    finish(failed)
}
