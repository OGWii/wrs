#![no_std]
#![no_main]

use ansnd::dsp::runtime::{self, Fault};
use ansnd::dsp::{Location, ParameterBlock};
use ansnd::{Config, Format, Output, Samples, Voices};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU32, Ordering};
use ogc_lwp_sys::{TICKS_PER_SECOND, now_ticks};
use ogc_sys::InterruptGuard;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[repr(align(32))]
struct Aligned([u8; 512]);
static INPUT: Aligned = Aligned([0; 512]);
static mut ARAM_LENGTHS: [u32; 2] = [0; 2];
const PHASE_MASK: [u32; 4] = [0, 7, 3, 0];
static PHASE: AtomicU32 = AtomicU32::new(0);
static CALLBACKS: AtomicU32 = AtomicU32::new(0);
static AUDIO: AtomicU32 = AtomicU32::new(0);
static FLAGS: AtomicU32 = AtomicU32::new(0);

struct Engine {
    voices: Voices<'static>,
    location: Location,
    initialized: bool,
    running: u32,
}
struct Holder(UnsafeCell<Option<Engine>>);
// SAFETY: Main installs once before attach. Only the serialized voice callback
// accesses the Engine after attachment.
unsafe impl Sync for Holder {}
static ENGINE: Holder = Holder(UnsafeCell::new(None));

#[used]
#[unsafe(no_mangle)]
static mut STARTUP_RESULT: [u32; 14] = [0; 14];

fn callback(blocks: &mut [ParameterBlock; 48]) {
    let e = unsafe { (&mut *ENGINE.0.get()).as_mut().unwrap() };
    let phase = PHASE.load(Ordering::Acquire) as usize;
    let running = PHASE_MASK[phase];
    let mut packed = 0;
    for (id, block) in blocks.iter_mut().enumerate().take(3) {
        let bit = 1 << id;
        if (running ^ e.running) & bit != 0 {
            if running & bit != 0 {
                e.voices.start(id, false).unwrap();
                if id == 1 {
                    e.voices.set_paused(id, true, false).unwrap();
                }
            } else {
                e.voices.stop(id).unwrap();
            }
        }
        if !e.initialized {
            *block = e.voices.pcm_addresses(id, e.location).unwrap();
        }
        e.voices.prepare_cycle(id, block).unwrap();
        packed |= (u32::from(block.bytes()[0x4d]) & 0xf0) << (id * 8);
    }
    e.initialized = true;
    e.running = running;
    FLAGS.store(packed, Ordering::Release);
    CALLBACKS.fetch_add(1, Ordering::Release);
}

fn postmix(_: &mut [u8; 960]) {
    AUDIO.fetch_add(1, Ordering::Release);
}

fn wait(mut f: impl FnMut() -> bool) -> bool {
    let start = now_ticks();
    loop {
        if f() { return true; }
        if now_ticks().wrapping_sub(start) >= TICKS_PER_SECOND as u64 {
            return false;
        }
        core::hint::spin_loop();
    }
}

fn aram_location() -> Option<Location> {
    let base = ogc_aram::init((&raw mut ARAM_LENGTHS).cast(), 2);
    let address = ogc_aram::alloc(INPUT.0.len() as u32);
    if base == 0 || address < base {
        return None;
    }
    unsafe { ogc_cache::dc_flush_range(INPUT.0.as_ptr().cast_mut().cast(), INPUT.0.len() as u32) };
    ogc_aram::start_dma_write(
        ogc_core::mem_virtual_to_physical(INPUT.0.as_ptr() as usize),
        address, INPUT.0.len() as u32,
    );
    wait(|| ogc_aram::get_dma_status() == 0).then_some(Location::GameCube {
        address, base, limit: ogc_aram::get_internal_size(),
    })
}

fn sample() -> u32 {
    match unsafe { runtime::active_voice_count() } {
        Ok(count) => count,
        Err(Fault::NotReady) => 0xffff_fffe,
        Err(Fault::MailTimeout) => 0xffff_fffd,
        Err(_) => u32::MAX,
    }
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mut result = [0; 14];
    if !cfg!(gamecube) || ogc_system::init_checked().is_err() {
        finish(result);
    }
    result[0] = 0x414e_534e;
    result[1] = sample();
    let Some(location) = aram_location() else { finish(result) };
    result[2] = 1;
    let samples = Samples::new(&INPUT.0, Format::Mono16Be, 256).unwrap();
    let output = Output::GameCube48;
    let mut voices = Voices::new(output);
    for id in 0..3 {
        assert_eq!(voices.allocate().unwrap(), id);
        let config = Config {
            samples, start: 0, loop_region: Some((0, 256)),
            rate: 48_000, pitch: 1.0, volume: [0.0, 0.0],
        };
        voices.configure_delayed(id, config, if id == 2 { 10_000_000 } else { 0 }).unwrap();
    }
    unsafe {
        ENGINE.0.get().write(Some(Engine { voices, location, initialized: false, running: 0 }));
        if runtime::attach(output, callback, Some(postmix)).is_err() { finish(result); }
    }
    result[3] = 1;
    if !wait(|| {
        let _guard = InterruptGuard::new();
        if unsafe { runtime::start_dma() }.is_ok() {
            result[4] = sample();
            true
        } else {
            false
        }
    }) {
        finish(result);
    }
    for (phase, expected_count) in [0, 3, 2, 0].into_iter().enumerate() {
        let before = CALLBACKS.load(Ordering::Acquire);
        PHASE.store(phase as u32, Ordering::Release);
        if !wait(|| {
            if CALLBACKS.load(Ordering::Acquire).wrapping_sub(before) < 4 {
                return false;
            }
            unsafe { let _ = runtime::service_mailbox(); }
            sample() == expected_count
        }) {
            result[5 + 2 * phase] = sample();
            result[6 + 2 * phase] = FLAGS.load(Ordering::Acquire);
            finish(result);
        }
        result[5 + 2 * phase] = expected_count;
        result[6 + 2 * phase] = FLAGS.load(Ordering::Acquire);
    }
    result[13] = AUDIO.load(Ordering::Acquire);
    finish(result)
}

fn finish(words: [u32; 14]) -> ! {
    unsafe { core::ptr::write_volatile(&raw mut STARTUP_RESULT, words) };
    startup_probe_complete()
}

#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn startup_probe_complete() -> ! {
    loop { core::hint::spin_loop(); }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    let mut result = [0; 14];
    result[0] = 0x5041_4e49;
    finish(result)
}
