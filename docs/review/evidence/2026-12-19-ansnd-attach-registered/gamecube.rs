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

const RESULT_WORDS: usize = 31;

static VOICES: AtomicU32 = AtomicU32::new(0);
static AUDIO_A: AtomicU32 = AtomicU32::new(0);
static AUDIO_B: AtomicU32 = AtomicU32::new(0);

static DSP_WORK: AtomicU32 = AtomicU32::new(0);
static DSP_BANK0: AtomicU32 = AtomicU32::new(0);
static DSP_BANK1: AtomicU32 = AtomicU32::new(0);

#[used]
#[unsafe(no_mangle)]
static mut STARTUP_RESULT: [u32; RESULT_WORDS] = [0; RESULT_WORDS];

fn voices(blocks: &mut [ParameterBlock; 48]) {
    DSP_WORK.store(blocks.as_ptr() as u32, Ordering::Relaxed);
    VOICES.fetch_add(1, Ordering::Release);
}
fn audio_a(bank: &mut [u8; 960]) {
    let address = bank.as_ptr() as u32;
    let first = DSP_BANK0.load(Ordering::Relaxed);
    if first == 0 {
        DSP_BANK0.store(address, Ordering::Relaxed);
    } else if first != address {
        DSP_BANK1.store(address, Ordering::Relaxed);
    }
    AUDIO_A.fetch_add(1, Ordering::Release);
}
fn audio_b(_: &mut [u8; 960]) {
    AUDIO_B.fetch_add(1, Ordering::Release);
}

fn observed(counter: &AtomicU32) -> u32 {
    counter.load(Ordering::Acquire)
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

fn probe_registered() -> [u32; RESULT_WORDS] {
    let mut report = [0; RESULT_WORDS];
    if !cfg!(gamecube) || ogc_system::init_checked().is_err() {
        return report;
    }
    report[0] = 0x4152_4547;
    // SAFETY: Only this normal owner thread controls AI/DSP. Callback targets
    // are permanent and only access atomics; unused voice images stay valid.
    unsafe {
        report[1] = u32::from(runtime::register_audio_callback(Some(audio_a)).is_none());
        report[2] = status(runtime::attach_registered(Output::GameCube32, voices));
        if report[2] != 1 {
            return report;
        }
        report[3] = u32::from(ogc_audio::get_dsp_sample_rate() == ogc_audio::AI_SAMPLERATE_32KHZ);
        report[4] = dma_off();
        report[5] = observed(&AUDIO_A);
        report[6] = u32::from(wait(|| runtime::start_dma().is_ok()));
        report[7] = u32::from(wait(|| observed(&AUDIO_A) >= 4 && observed(&VOICES) >= 4));
        report[8] = observed(&AUDIO_B);

        report[9] = u32::from(wait(|| runtime::retire().is_ok()));
        if report[9] == 0 {
            return report;
        }
        report[10] = dma_off();
        let a_before_switch = observed(&AUDIO_A);
        let previous = runtime::register_audio_callback(Some(audio_b));
        report[11] = u32::from(previous.is_some_and(|callback| {
            core::ptr::fn_addr_eq(callback, audio_a as runtime::AudioCallback)
        }));
        report[12] = u32::from(matches!(
            runtime::active_voice_count(),
            Err(Fault::NotReady)
        ));
        report[13] = observed(&AUDIO_B);

        let b_before_reattach = observed(&AUDIO_B);
        report[14] = status(runtime::attach_registered(Output::GameCube48, voices));
        if report[14] != 1 {
            return report;
        }
        report[15] = u32::from(ogc_audio::get_dsp_sample_rate() == ogc_audio::AI_SAMPLERATE_48KHZ);
        report[16] = dma_off();
        report[17] = u32::from(observed(&AUDIO_B) == b_before_reattach);
        report[18] = u32::from(
            wait(|| runtime::start_dma().is_ok())
                && wait(|| observed(&AUDIO_B).wrapping_sub(b_before_reattach) >= 4),
        );
        report[19] = u32::from(observed(&AUDIO_A) == a_before_switch);
        report[20] = u32::from(wait(|| runtime::retire().is_ok()));
        if report[20] == 0 {
            return report;
        }
        report[21] = u32::from(
            runtime::register_audio_callback(None).is_some_and(|callback| {
                core::ptr::fn_addr_eq(callback, audio_b as runtime::AudioCallback)
            }),
        );

        let b_before_none = observed(&AUDIO_B);
        let voices_before_none = observed(&VOICES);
        report[22] = status(runtime::attach_registered(Output::GameCube32, voices));
        if report[22] != 1 {
            return report;
        }
        report[23] = u32::from(
            wait(|| runtime::start_dma().is_ok())
                && wait(|| observed(&VOICES).wrapping_sub(voices_before_none) >= 4),
        );
        report[24] = u32::from(
            wait(|| runtime::active_voice_count() == Ok(0))
                && observed(&AUDIO_A) == a_before_switch
                && observed(&AUDIO_B) == b_before_none,
        );
        report[25] = u32::from(wait(|| runtime::retire().is_ok()));
        report[26] = dma_off();
        report[27] = u32::from(matches!(
            runtime::active_voice_count(),
            Err(Fault::NotReady)
        ));
    }
    report
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mut result = probe_registered();
    result[RESULT_WORDS - 3..].copy_from_slice(&[
        DSP_WORK.load(Ordering::Relaxed),
        DSP_BANK0.load(Ordering::Relaxed),
        DSP_BANK1.load(Ordering::Relaxed),
    ]);
    finish(result)
}

fn finish(report: [u32; RESULT_WORDS]) -> ! {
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
    let mut failed = [0; RESULT_WORDS];
    failed[0] = 0x5041_4e49;
    finish(failed)
}
