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

#[used]
#[unsafe(no_mangle)]
static mut ANSND_COUNT_RESULT: [u32; 10] = [0; 10];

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

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mut result = [0; 10];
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
    // SAFETY: This probe is the exclusive AI/DSP owner. Input and callback state stay live.
    unsafe {
        result[1] = matches!(runtime::active_voice_count(), Err(runtime::Fault::NotReady)).into();
        result[2] = runtime::attach(OUTPUT, set_voices, Some(audio))
            .is_ok()
            .into();
        if result[2] != 0 && wait(|| runtime::start_dma().is_ok()) {
            for stage in 0..=4 {
                result[3 + stage as usize] = observe(stage);
            }
            result[8] = MIXED_PCM.load(Ordering::Acquire).into();
            result[9] = (wait(|| runtime::retire().is_ok())
                && matches!(runtime::active_voice_count(), Err(runtime::Fault::NotReady)))
            .into();
        }
    }
    finish(result)
}

fn finish(words: [u32; 10]) -> ! {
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
    finish([0x50414e49, 0, 0, 0, 0, 0, 0, 0, 0, 0])
}
