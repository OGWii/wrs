#![no_std]
#![no_main]

use ansnd::dsp::{Location, ParameterBlock, runtime};
use ansnd::{Config, Error, Format, Output, Samples, Voices};
use core::cell::UnsafeCell;
use core::hint::spin_loop;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
extern crate ogc_sys;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

const OUTPUT: Output = Output::Wii48;
const TICKS_PER_SECOND: u64 = 60_750_000;
const TIMEOUT: u64 = 2 * TICKS_PER_SECOND;
const RESULT_WORDS: usize = 38;

#[repr(align(32))]
struct Pcm([u8; 960]);

const fn pcm() -> [u8; 960] {
    let mut data = [0; 960];
    let mut byte = 0;
    while byte < data.len() {
        if byte % 64 < 32 {
            data[byte] = 0x20;
        } else {
            data[byte] = 0xe0;
        }
        byte += 2;
    }
    data
}

static INPUT: Pcm = Pcm(pcm());

fn sample_location() -> Location {
    // SAFETY: The immutable aligned sample region stays live for the whole probe.
    unsafe { ogc_cache::dc_flush_range(INPUT.0.as_ptr().cast(), INPUT.0.len() as u32) };
    Location::Wii(ogc_core::mem_virtual_to_physical(INPUT.0.as_ptr() as usize))
}

type Stage = [ParameterBlock; 4];
type Images = [Option<Stage>; 4];
struct Fixture(UnsafeCell<Images>);
// SAFETY: Only main writes before attach; only the serialized IRQ callback takes images afterward.
unsafe impl Sync for Fixture {}
static IMAGES: Fixture = Fixture(UnsafeCell::new([const { None }; 4]));
static DESIRED: AtomicU32 = AtomicU32::new(0);
static LOADED: AtomicU32 = AtomicU32::new(0);
static PUBLISHED: AtomicU32 = AtomicU32::new(u32::MAX);
static MIXED_PCM: AtomicBool = AtomicBool::new(false);
static ALTERNATE_VOICES: AtomicBool = AtomicBool::new(false);
static ALTERNATE_AUDIO: AtomicBool = AtomicBool::new(false);
static DEFAULT_AUDIO: AtomicBool = AtomicBool::new(false);

static DSP_WORK: AtomicU32 = AtomicU32::new(0);
static DSP_BANK0: AtomicU32 = AtomicU32::new(0);
static DSP_BANK1: AtomicU32 = AtomicU32::new(0);

#[used]
#[unsafe(no_mangle)]
static mut ANSND_COUNT_RESULT: [u32; RESULT_WORDS] = [0; RESULT_WORDS];

fn make_stage(location: Location, running: usize) -> Result<Stage, Error> {
    let mut pool = Voices::new(OUTPUT);
    let samples = Samples::new(&INPUT.0, Format::Mono16Be, 480)?;
    let mut blocks = [const { None }; 4];
    for (index, slot) in blocks.iter_mut().enumerate() {
        let voice = pool.allocate()?;
        pool.configure_delayed(
            voice,
            Config {
                samples,
                start: 0,
                loop_region: Some((0, 480)),
                rate: 48_000,
                pitch: 1.0,
                volume: [0.5, 0.5],
            },
            if index == 2 { 5_000_000 } else { 0 },
        )?;
        if index < running {
            pool.start(voice, false)?;
        }
        if index == 1 {
            pool.set_paused(voice, true, false)?;
        }
        let mut block = pool.pcm_addresses(voice, location)?;
        pool.prepare_cycle(voice, &mut block)?;
        *slot = Some(block);
    }
    Ok(blocks.map(Option::unwrap))
}

fn set_voices(blocks: &mut [ParameterBlock; 48]) {
    DSP_WORK.store(blocks.as_ptr() as u32, Ordering::Relaxed);
    let stage = DESIRED.load(Ordering::Acquire);
    if stage == LOADED.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: ANSND calls this after releasing the blocks and serializes IRQ callbacks.
    let images = unsafe { &mut *IMAGES.0.get() };
    if let Some(stage_blocks) = images[(stage - 1) as usize].take() {
        for (destination, source) in blocks.iter_mut().zip(stage_blocks) {
            *destination = source;
        }
        LOADED.store(stage, Ordering::Relaxed);
    }
}

fn audio(bank: &mut [u8; 960]) {
    let address = bank.as_ptr() as u32;
    let first = DSP_BANK0.load(Ordering::Relaxed);
    if first == 0 {
        DSP_BANK0.store(address, Ordering::Relaxed);
    } else if first != address {
        DSP_BANK1.store(address, Ordering::Relaxed);
    }
    if bank.iter().any(|&byte| byte != 0) {
        MIXED_PCM.store(true, Ordering::Relaxed);
    }
    PUBLISHED.store(LOADED.load(Ordering::Relaxed), Ordering::Release);
}

fn wait(mut condition: impl FnMut() -> bool) -> bool {
    let start = ogc_system::time();
    loop {
        if condition() {
            return true;
        }
        if ogc_system::time().wrapping_sub(start) >= TIMEOUT {
            return false;
        }
        spin_loop();
    }
}

fn observe(stage: u32) -> u32 {
    DESIRED.store(stage, Ordering::Release);
    let mut count = None;
    if wait(|| {
        if PUBLISHED.load(Ordering::Acquire) != stage {
            return false;
        }
        // SAFETY: The application thread is the exclusive owner, not a callback.
        count = unsafe { runtime::active_voice_count() }.ok();
        count.is_some()
    }) {
        count.unwrap()
    } else {
        u32::MAX
    }
}

fn alternate_voices(_: &mut [ParameterBlock; 48]) {
    ALTERNATE_VOICES.store(true, Ordering::Release);
}

fn alternate_audio(_: &mut [u8; 960]) {
    ALTERNATE_AUDIO.store(true, Ordering::Release);
}

fn dma_profile() -> (u32, bool, u32) {
    let audio = ogc_audio::snapshot();
    (
        u32::from(audio.dsp_sample_rate),
        audio.dma_callback_registered,
        ogc_audio::get_dma_enable_flag(),
    )
}

fn probe_attach(result: &mut [u32; RESULT_WORDS]) {
    let original = dma_profile();
    // SAFETY: Main is the exclusive AI/DSP owner. Both sets of callbacks are
    // nonblocking. The published sample mapping stays live through retirement.
    unsafe {
        result[1] = matches!(runtime::active_voice_count(), Err(runtime::Fault::NotReady)).into();
        result[10] = (matches!(
            runtime::attach(Output::GameCube96, alternate_voices, Some(alternate_audio)),
            Err(runtime::Fault::UnsupportedRate)
        ) && dma_profile() == original
            && matches!(runtime::active_voice_count(), Err(runtime::Fault::NotReady)))
        .into();

        result[2] = runtime::attach(OUTPUT, set_voices, Some(audio))
            .is_ok()
            .into();
        if result[2] == 0 {
            return;
        }
        let cold = (ogc_audio::AI_SAMPLERATE_48KHZ, false, 0);
        result[11] = (dma_profile() == cold).into();
        result[12] = (matches!(
            runtime::attach(Output::Wii32, alternate_voices, Some(alternate_audio)),
            Err(runtime::Fault::Busy)
        ) && dma_profile() == cold)
            .into();

        if !wait(|| runtime::start_dma().is_ok()) {
            return;
        }
        result[3] = observe(0);
        result[4] = observe(1);
        let running = dma_profile();
        result[13] = (matches!(
            runtime::attach(Output::Wii32, alternate_voices, Some(alternate_audio)),
            Err(runtime::Fault::Busy)
        ) && running.0 == ogc_audio::AI_SAMPLERATE_48KHZ
            && running.1
            && running.2 != 0
            && dma_profile() == running)
            .into();

        for stage in 2..=4 {
            result[3 + stage as usize] = observe(stage);
        }
        result[8] = MIXED_PCM.load(Ordering::Acquire).into();
        result[14] = (!ALTERNATE_VOICES.load(Ordering::Acquire)
            && !ALTERNATE_AUDIO.load(Ordering::Acquire))
        .into();
        result[9] = (wait(|| runtime::retire().is_ok())
            && matches!(runtime::active_voice_count(), Err(runtime::Fault::NotReady)))
        .into();
        let retired = dma_profile();
        result[15] = (!retired.1 && retired.2 == 0).into();
        if result[9] == 0 {
            return;
        }

        result[16] = (runtime::attach(Output::Wii32, alternate_voices, Some(alternate_audio))
            .is_ok()
            && dma_profile() == (ogc_audio::AI_SAMPLERATE_32KHZ, false, 0))
            .into();
        if !wait(|| runtime::start_dma().is_ok()) {
            return;
        }
        result[17] = wait(|| {
            ALTERNATE_VOICES.load(Ordering::Acquire) && ALTERNATE_AUDIO.load(Ordering::Acquire)
        })
        .into();
        result[18] = (wait(|| runtime::retire().is_ok())
            && !ogc_audio::snapshot().dma_callback_registered
            && ogc_audio::get_dma_enable_flag() == 0
            && matches!(runtime::active_voice_count(), Err(runtime::Fault::NotReady)))
        .into();
    }
}

fn default_audio(_: &mut [u8; 960]) {
    DEFAULT_AUDIO.store(true, Ordering::Release);
}

fn probe_attach_default(result: &mut [u32; RESULT_WORDS]) {
    // The previous attachment selected 32 kHz and retired successfully.
    // A different starting rate proves that default attachment changes it.
    result[19] =
        (result[18] == 1 && dma_profile() == (ogc_audio::AI_SAMPLERATE_32KHZ, false, 0)).into();
    if result[19] == 0 {
        return;
    }
    ALTERNATE_VOICES.store(false, Ordering::Release);
    ALTERNATE_AUDIO.store(false, Ordering::Release);

    // SAFETY: Main still exclusively owns AI/DSP. The static callbacks are
    // nonblocking; alternate_voices leaves the cold zeroed blocks inactive.
    unsafe {
        result[20] = runtime::register_audio_callback(Some(default_audio))
            .is_none()
            .into();
        let attached = runtime::attach_default(alternate_voices).is_ok();
        result[21] = (attached
            && dma_profile() == (ogc_audio::AI_SAMPLERATE_48KHZ, false, 0)
            && !DEFAULT_AUDIO.load(Ordering::Acquire))
        .into();
        if !attached {
            runtime::register_audio_callback(None);
            return;
        }
        result[22] = wait(|| runtime::start_dma().is_ok()).into();
        result[23] = (result[22] == 1
            && wait(|| {
                ALTERNATE_VOICES.load(Ordering::Acquire) && DEFAULT_AUDIO.load(Ordering::Acquire)
            })
            && !ALTERNATE_AUDIO.load(Ordering::Acquire)
            && ogc_audio::get_dsp_sample_rate() == ogc_audio::AI_SAMPLERATE_48KHZ
            && ogc_audio::get_dma_enable_flag() != 0)
            .into();

        if wait(|| runtime::retire().is_ok()) {
            let previous = runtime::register_audio_callback(None);
            result[24] = (dma_profile() == (ogc_audio::AI_SAMPLERATE_48KHZ, false, 0)
                && matches!(runtime::active_voice_count(), Err(runtime::Fault::NotReady))
                && previous.is_some_and(|callback| {
                    core::ptr::fn_addr_eq(callback, default_audio as runtime::AudioCallback)
                }))
            .into();
        }
    }
}

fn probe_attach_registered(result: &mut [u32; RESULT_WORDS]) {
    // The previous 48 kHz attachment must have retired before this probe.
    result[25] =
        (result[24] == 1 && dma_profile() == (ogc_audio::AI_SAMPLERATE_48KHZ, false, 0)).into();
    if result[25] == 0 {
        return;
    }
    let callbacks = [
        (
            default_audio as runtime::AudioCallback,
            &DEFAULT_AUDIO,
            &ALTERNATE_AUDIO,
        ),
        (
            alternate_audio as runtime::AudioCallback,
            &ALTERNATE_AUDIO,
            &DEFAULT_AUDIO,
        ),
    ];
    let mut previous_registration = None;
    for (index, (callback, seen, other)) in callbacks.into_iter().enumerate() {
        let field = 26 + 4 * index;
        seen.store(false, Ordering::Release);
        other.store(false, Ordering::Release);
        ALTERNATE_VOICES.store(false, Ordering::Release);

        // SAFETY: Main owns AI/DSP. The previous attachment has retired.
        // The static callbacks are nonblocking and use the cold zeroed voice blocks.
        unsafe {
            let previous = runtime::register_audio_callback(Some(callback));
            result[field] = match (previous, previous_registration) {
                (None, None) => 1,
                (Some(actual), Some(expected)) => core::ptr::fn_addr_eq(actual, expected).into(),
                _ => 0,
            };
            let attached = runtime::attach_registered(Output::Wii32, alternate_voices).is_ok();
            result[field + 1] = (attached
                && dma_profile() == (ogc_audio::AI_SAMPLERATE_32KHZ, false, 0)
                && !seen.load(Ordering::Acquire)
                && !other.load(Ordering::Acquire))
            .into();
            if !attached {
                runtime::register_audio_callback(None);
                return;
            }
            result[field + 2] = (wait(|| runtime::start_dma().is_ok())
                && wait(|| {
                    ALTERNATE_VOICES.load(Ordering::Acquire) && seen.load(Ordering::Acquire)
                })
                && !other.load(Ordering::Acquire)
                && ogc_audio::get_dsp_sample_rate() == ogc_audio::AI_SAMPLERATE_32KHZ
                && ogc_audio::get_dma_enable_flag() != 0)
                .into();
            result[field + 3] = (wait(|| runtime::retire().is_ok())
                && dma_profile() == (ogc_audio::AI_SAMPLERATE_32KHZ, false, 0)
                && matches!(runtime::active_voice_count(), Err(runtime::Fault::NotReady)))
            .into();
        }
        if result[field + 3] == 0 {
            return;
        }
        previous_registration = Some(callback);
    }

    // SAFETY: The second attachment has retired. No callback can observe
    // this cleanup; its return identifies the registration that was removed.
    let previous = unsafe { runtime::register_audio_callback(None) };
    result[34] = previous
        .is_some_and(|callback| {
            core::ptr::fn_addr_eq(callback, alternate_audio as runtime::AudioCallback)
        })
        .into();
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mut result = [0; RESULT_WORDS];
    if ogc_system::init_checked().is_err() {
        result[0] = 0x494e_4954;
        finish(result);
    }
    result[0] = 0x414e5343;
    let location = sample_location();
    for (index, active) in [1, 2, 3, 0].into_iter().enumerate() {
        let block = make_stage(location, active).unwrap();
        // SAFETY: Before attach there are no callbacks or other access to IMAGES.
        unsafe { (*IMAGES.0.get())[index] = Some(block) };
    }
    probe_attach(&mut result);
    probe_attach_default(&mut result);
    probe_attach_registered(&mut result);
    result[RESULT_WORDS - 3..].copy_from_slice(&[
        DSP_WORK.load(Ordering::Relaxed),
        DSP_BANK0.load(Ordering::Relaxed),
        DSP_BANK1.load(Ordering::Relaxed),
    ]);
    finish(result)
}

fn finish(words: [u32; RESULT_WORDS]) -> ! {
    // SAFETY: Only main writes the report memory. The host reads it after the completion breakpoint.
    unsafe { core::ptr::write_volatile(&raw mut ANSND_COUNT_RESULT, words) };
    ansnd_count_complete()
}

#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn ansnd_count_complete() -> ! {
    loop {
        spin_loop();
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    let mut result = [0; RESULT_WORDS];
    result[0] = 0x50414e49;
    finish(result)
}
