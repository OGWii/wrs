#![no_std]
#![no_main]

use ansnd::dsp::{Adpcm, History, Location, ParameterBlock, runtime};
use ansnd::{Config, Error, Format, Output, Samples, Voices};
use core::cell::UnsafeCell;
use core::hint::spin_loop;
use core::sync::atomic::{AtomicU32, Ordering};
extern crate ogc_sys;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

const STAGES: usize = 6;
const FRAMES: usize = 240;
const TIMEOUT: u64 = 2 * 60_750_000;
const REPORT_WORDS: usize = 4 + STAGES * 4;

#[repr(align(32))]
struct Frames([u8; 32]);

const fn fixture(guard_code: u8) -> Frames {
    let mut bytes = [0; 32];
    bytes[8] = 0x0c;
    let mut index = 9;
    while index < 16 {
        bytes[index] = guard_code;
        index += 1;
    }
    Frames(bytes)
}

static POSITIVE_GUARD: Frames = fixture(0x77);
static NEGATIVE_GUARD: Frames = fixture(0x99);

struct Images(UnsafeCell<[Option<ParameterBlock>; STAGES]>);
// SAFETY: Main installs images before attach. Only the serialized voice callback takes them.
unsafe impl Sync for Images {}
static IMAGES: Images = Images(UnsafeCell::new([const { None }; STAGES]));

static DESIRED: AtomicU32 = AtomicU32::new(0);
static LOADED: AtomicU32 = AtomicU32::new(0);
static MIXED: AtomicU32 = AtomicU32::new(0);
static CAPTURED: AtomicU32 = AtomicU32::new(0);

#[used]
#[unsafe(no_mangle)]
static mut ANSND_ADPCM_REPORT: [u32; REPORT_WORDS] = [0; REPORT_WORDS];
#[used]
#[unsafe(no_mangle)]
static mut ANSND_ADPCM_PCM: [[i16; FRAMES]; STAGES] = [[0; FRAMES]; STAGES];

fn word(block: &ParameterBlock, index: usize) -> u16 {
    let offset = 2 * index;
    u16::from_be_bytes([block.bytes()[offset], block.bytes()[offset + 1]])
}

fn address(block: &ParameterBlock, index: usize) -> u32 {
    u32::from(word(block, index)) << 16 | u32::from(word(block, index + 1))
}

fn make_image(stage: usize) -> Result<ParameterBlock, Error> {
    let input = if stage == 1 || stage == 3 {
        &NEGATIVE_GUARD
    } else {
        &POSITIVE_GUARD
    };
    // For 14 samples, C converts the count itself to end nibble 18.
    // Configure 15 valid samples here to reach 18 through the checked Rust
    // builder without asking the DSP to read past the mapped allocation.
    let wide = (2..4).contains(&stage);
    let looping = stage >= 4;
    // The 14-sample image borrows the next initialized block as mapped guard
    // backing. The 15-sample image uses those same bytes as logical input.
    let samples = Samples::new(&input.0[..16], Format::Adpcm, if wide { 15 } else { 14 })?;

    // SAFETY: The immutable aligned buffer stays live until retire. Each location
    // below is checked by adpcm_addresses against the complete declared allocation.
    unsafe { ogc_cache::dc_flush_range(input.0.as_ptr().cast(), input.0.len() as u32) };
    let location = Location::Wii(ogc_core::mem_virtual_to_physical(input.0.as_ptr() as usize));
    let mut voices = Voices::new(Output::Wii48);
    let voice = voices.allocate()?;
    voices.configure(
        voice,
        Config {
            samples,
            start: 0,
            loop_region: looping.then_some((1, 14)),
            rate: 48_000,
            pitch: 1.0,
            volume: [0.5, 0.5],
        },
    )?;
    voices.start(voice, false)?;
    let mut coefficients = [0; 16];
    coefficients[..2].copy_from_slice(&[1024, 1024]);
    let codec = Adpcm {
        coefficients,
        gain: 0,
        initial: History {
            predictor_scale: 0,
            previous: [4096, 4096],
        },
        loop_history: looping.then_some(History {
            predictor_scale: 0,
            previous: if stage == 4 {
                [4096, 4096]
            } else {
                [-4096, -4096]
            },
        }),
    };
    let mut block = voices.adpcm_addresses(voice, location, &codec)?;
    voices.prepare_cycle(voice, &mut block)?;
    Ok(block)
}

fn set_voices(blocks: &mut [ParameterBlock; 48]) {
    let loaded = LOADED.load(Ordering::Relaxed);
    // The returned bank was mixed with the previously published parameters.
    MIXED.store(loaded, Ordering::Relaxed);
    let desired = DESIRED.load(Ordering::Acquire);
    if desired == loaded {
        return;
    }
    // SAFETY: The runtime calls after the DSP releases the block, and serializes callbacks.
    let images = unsafe { &mut *IMAGES.0.get() };
    if let Some(block) = images[(desired - 1) as usize].take() {
        blocks[0] = block;
        LOADED.store(desired, Ordering::Relaxed);
    }
}

fn audio(bank: &mut [u8; 960]) {
    let stage = MIXED.load(Ordering::Relaxed);
    if stage == 0 || CAPTURED.load(Ordering::Relaxed) >= stage {
        return;
    }
    // SAFETY: Only the serialized post-mix callback writes the first bank
    // for this stage. The debugger reads it after completion.
    let output = unsafe {
        (&raw mut ANSND_ADPCM_PCM)
            .cast::<[i16; FRAMES]>()
            .add((stage - 1) as usize)
    };
    let mut left = [0; FRAMES];
    for (sample, frame) in left.iter_mut().zip(bank.as_chunks::<4>().0) {
        *sample = i16::from_be_bytes([frame[0], frame[1]]);
    }
    unsafe { core::ptr::write_volatile(output, left) };
    CAPTURED.store(stage, Ordering::Release);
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

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mut report = [0; REPORT_WORDS];
    if ogc_system::init_checked().is_err() {
        finish(report);
    }
    report[0] = 0x4144_504d;
    for stage in 0..STAGES {
        let block = make_image(stage).unwrap();
        let line = 4 + 4 * stage;
        let base = address(&block, 0x2d);
        report[line] = address(&block, 0x31) - base;
        report[line + 1] = address(&block, 0x2f) - base;
        report[line + 2] = address(&block, 0x3b).saturating_sub(base);
        report[line + 3] = u32::from(word(&block, 0x3e));
        // SAFETY: No callbacks can access this storage before attachment.
        unsafe { (*IMAGES.0.get())[stage] = Some(block) };
    }

    // SAFETY: This is the only AI/DSP owner. Callback storage and buffers remain resident.
    unsafe {
        report[1] = runtime::attach(Output::Wii48, set_voices, Some(audio))
            .is_ok()
            .into();
        if report[1] != 0 && wait(|| runtime::start_dma().is_ok()) {
            for stage in 1..=STAGES as u32 {
                DESIRED.store(stage, Ordering::Release);
                if !wait(|| CAPTURED.load(Ordering::Acquire) >= stage) {
                    break;
                }
            }
            report[2] = CAPTURED.load(Ordering::Acquire);
            report[3] = wait(|| runtime::retire().is_ok()).into();
        }
    }
    finish(report)
}

fn finish(words: [u32; REPORT_WORDS]) -> ! {
    // SAFETY: Main writes the final header before the debugger reads it.
    unsafe { core::ptr::write_volatile(&raw mut ANSND_ADPCM_REPORT, words) };
    ansnd_adpcm_complete()
}

#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn ansnd_adpcm_complete() -> ! {
    loop {
        spin_loop();
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    let mut result = [0; REPORT_WORDS];
    result[0] = 0x5041_4e49;
    finish(result)
}
