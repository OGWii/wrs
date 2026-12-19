#![no_std]
#![no_main]

#[cfg(all(feature = "clip", feature = "half-rate"))]
compile_error!("clip and half-rate are separate fixtures");

use ansnd::dsp::runtime::{self, Fault};
use ansnd::dsp::{Location, ParameterBlock};
use ansnd::{Config, Error, Format, Output, Samples, Voices};
use core::cell::UnsafeCell;
use core::hint::spin_loop;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
extern crate ogc_sys;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

const FRAMES: usize = 1536;
const BANK_SIZE: usize = 960;
const CAPTURED_BANKS: usize = 3;
const CLIP: bool = cfg!(feature = "clip");
const VOICE_COUNT: usize = if CLIP { 2 } else { 1 };
const CLIP_PLATEAUS: [i16; 6] = [30_000, -30_000, 4096, -4096, 24_000, -24_000];
const INPUT_RATE: u32 = if cfg!(feature = "half-rate") {
    24_000
} else {
    48_000
};
const MARKER: u32 = 0x5043_4d42;
const OUTPUT: Output = if cfg!(gamecube) {
    Output::GameCube48
} else {
    Output::Wii48
};
const TIME_LIMIT: u64 = if cfg!(gamecube) {
    2 * 40_500_000
} else {
    2 * 60_750_000
};

#[repr(align(32))]
struct AlignedInput([u8; FRAMES * 2]);

const fn make_input() -> AlignedInput {
    let mut input = [0; FRAMES * 2];
    let mut index = 0;
    while index < FRAMES {
        let plateau = index / 120;
        let value = if CLIP {
            CLIP_PLATEAUS[plateau % CLIP_PLATEAUS.len()]
        } else {
            ((plateau % 11) as i16 - 5) * 2048
        };
        let [hi, lo] = value.to_be_bytes();
        input[2 * index] = hi;
        input[2 * index + 1] = lo;
        index += 1;
    }
    AlignedInput(input)
}
static INPUT: AlignedInput = make_input();

struct Engine {
    voices: Voices<'static>,
    images: [(usize, Option<ParameterBlock>); VOICE_COUNT],
}

struct EngineSlot(UnsafeCell<Option<Engine>>);
// SAFETY: The owner installs the slot before attachment. Only the serialized
// DSP interrupt callback accesses it afterward.
unsafe impl Sync for EngineSlot {}
static ENGINE: EngineSlot = EngineSlot(UnsafeCell::new(None));

static CALLBACK_FAILED: AtomicBool = AtomicBool::new(false);
static COUNT: AtomicU32 = AtomicU32::new(0);
static LEADING_ZERO: AtomicU32 = AtomicU32::new(0);
static POINTERS: [AtomicU32; CAPTURED_BANKS] = [const { AtomicU32::new(0) }; CAPTURED_BANKS];

#[used]
#[unsafe(no_mangle)]
static mut PCM_BANKS: [[u8; BANK_SIZE]; CAPTURED_BANKS] = [[0; BANK_SIZE]; CAPTURED_BANKS];

#[used]
#[unsafe(no_mangle)]
static mut PCM_META: [u32; 9] = [0; 9];

fn stage(location: Location) -> Result<Engine, Error> {
    let mut voices = Voices::new(OUTPUT);
    let samples = Samples::new(&INPUT.0, Format::Mono16Be, FRAMES as u32)?;
    let mut images = [const { (0, None) }; VOICE_COUNT];
    let config = Config {
        samples,
        start: 0,
        loop_region: None,
        rate: INPUT_RATE,
        pitch: 1.0,
        volume: if CLIP { [1.0, 1.0] } else { [0.5, 0.25] },
    };
    for slot in &mut images {
        let id = voices.allocate()?;
        voices.configure(id, config)?;
        voices.start(id, false)?;
        *slot = (id, Some(voices.pcm_addresses(id, location)?));
    }
    Ok(Engine { voices, images })
}

fn voices(blocks: &mut [ParameterBlock; 48]) {
    // SAFETY: The DSP runtime serializes callbacks. The normal owner no
    // longer accesses this engine after attachment.
    let Some(engine) = (unsafe { &mut *ENGINE.0.get() }).as_mut() else {
        CALLBACK_FAILED.store(true, Ordering::Release);
        return;
    };
    for (id, initial_image) in &mut engine.images {
        let block = &mut blocks[*id];
        if let Some(initial) = initial_image.take() {
            *block = initial;
        }
        if engine.voices.prepare_cycle(*id, block).is_err() {
            CALLBACK_FAILED.store(true, Ordering::Release);
        }
    }
}

fn postmix(bank: &mut [u8; BANK_SIZE]) {
    let index = COUNT.load(Ordering::Relaxed) as usize;
    if index >= CAPTURED_BANKS {
        return;
    }
    if index == 0 && bank.iter().all(|&byte| byte == 0) {
        LEADING_ZERO.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // SAFETY: The serialized callback owns the next distinct capture slot.
    // The debugger reads it only at the completion breakpoint.
    unsafe {
        let destination = (&raw mut PCM_BANKS).cast::<[u8; BANK_SIZE]>().add(index);
        core::ptr::copy_nonoverlapping(bank, destination, 1);
    }
    POINTERS[index].store(bank.as_ptr() as u32, Ordering::Relaxed);
    COUNT.store((index + 1) as u32, Ordering::Release);
}

fn wait(mut ready: impl FnMut() -> bool) -> bool {
    let start = ogc_system::time();
    loop {
        if ready() {
            return true;
        }
        if ogc_system::time().wrapping_sub(start) >= TIME_LIMIT {
            return false;
        }
        spin_loop();
    }
}

fn wait_runtime(mut operation: impl FnMut() -> Result<(), Fault>) -> bool {
    let mut result = false;
    wait(|| match operation() {
        Ok(()) => {
            result = true;
            true
        }
        Err(Fault::NotReady | Fault::MailTimeout) => false,
        Err(_) => true,
    }) && result
}

fn input_location() -> Option<Location> {
    // SAFETY: The source is permanent, 32-byte aligned, and a full number of cache lines.
    unsafe { ogc_cache::dc_flush_range(INPUT.0.as_ptr().cast(), INPUT.0.len() as u32) };
    let mram = ogc_core::mem_virtual_to_physical(INPUT.0.as_ptr() as usize);
    #[cfg(not(gamecube))]
    {
        Some(Location::Wii(mram))
    }
    #[cfg(gamecube)]
    {
        static mut ARAM_LENGTHS: [u32; 2] = [0; 2];
        let base = ogc_aram::init((&raw mut ARAM_LENGTHS).cast(), 2);
        let length = INPUT.0.len() as u32;
        let limit = ogc_aram::get_internal_size();
        if base == 0
            || base.checked_add(length).is_none_or(|end| end > limit)
            || !wait(|| ogc_aram::get_dma_status() == 0)
        {
            return None;
        }
        let address = ogc_aram::alloc(length);
        if address & 31 != 0
            || address < base
            || address.checked_add(length).is_none_or(|end| end > limit)
        {
            return None;
        }
        // This guest is the only ARAM owner. Keep the allocation and static
        // allocator records through all DSP activity, including error paths.
        ogc_aram::start_dma_write(mram, address, length);
        wait(|| ogc_aram::get_dma_status() == 0).then_some(Location::GameCube {
            address,
            base,
            limit,
        })
    }
}

fn probe() -> u32 {
    if ogc_system::init_checked().is_err() {
        return 2;
    }
    let Some(location) = input_location() else {
        return 3;
    };
    let Ok(engine) = stage(location) else {
        return 4;
    };
    // SAFETY: The main thread owns the static engine before attachment.
    unsafe { *ENGINE.0.get() = Some(engine) };
    // SAFETY: The owner is the only normal thread using AI and DSP. Callback
    // state, sample regions and ARAM stay resident even if retirement fails.
    unsafe {
        if runtime::attach(OUTPUT, voices, Some(postmix)).is_err() {
            return 5;
        }
        let started = wait_runtime(|| runtime::start_dma());
        let captured = started
            && wait(|| {
                COUNT.load(Ordering::Acquire) == CAPTURED_BANKS as u32
                    || CALLBACK_FAILED.load(Ordering::Acquire)
            });
        if !wait_runtime(|| runtime::retire()) {
            return 8;
        }
        if !started {
            return 6;
        }
        if !captured
            || CALLBACK_FAILED.load(Ordering::Acquire)
            || COUNT.load(Ordering::Acquire) != CAPTURED_BANKS as u32
        {
            return 7;
        }
    }
    1
}

fn finish(status: u32) -> ! {
    let count = COUNT.load(Ordering::Acquire);
    let meta = [
        MARKER,
        status,
        LEADING_ZERO.load(Ordering::Relaxed),
        count,
        POINTERS[0].load(Ordering::Relaxed),
        POINTERS[1].load(Ordering::Relaxed),
        POINTERS[2].load(Ordering::Relaxed),
        INPUT_RATE,
        u32::from(CLIP),
    ];
    // SAFETY: Only this terminal path writes the report, before the stop symbol.
    unsafe { (&raw mut PCM_META).write_volatile(meta) };
    pcm_complete()
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    finish(probe())
}

#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn pcm_complete() -> ! {
    loop {
        spin_loop();
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    finish(9)
}
