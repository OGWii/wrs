#![no_std]
#![no_main]

use ansnd::dsp::runtime::{self, Fault};
use ansnd::dsp::{Adpcm, History, Location, ParameterBlock};
use ansnd::{Config, Error, Format, Output, Samples, Voices};
use core::cell::UnsafeCell;
use core::fmt;
use core::hint::{black_box, spin_loop};
use core::ptr::{copy_nonoverlapping, null_mut};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use ogc_system as system;
use ogc_video as video;

extern crate ogc_sys;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[cfg(not(gamecube))]
const OUTPUT: Output = Output::Wii48;
#[cfg(gamecube)]
const OUTPUT: Output = Output::GameCube48;

const SAMPLE_RATE: u32 = 48_000;
const BLOCK_BYTES: usize = 8;
const BLOCK_SAMPLES: usize = 14;
const BLOCKS: usize = 36;
const LOGICAL_FRAMES: usize = BLOCKS * BLOCK_SAMPLES;
const LOGICAL_BYTES: usize = BLOCKS * BLOCK_BYTES;
const BACKING_BYTES: usize = LOGICAL_BYTES + 32;
const BANK_BYTES: usize = 960;
const BANKS: usize = 4;
const TIME_LIMIT: u64 = 60_750_000 * 2;
const DISPLAY_HOLD: u64 = 60_750_000 * 3;
const VIDEO_TIMEOUT_US: u64 = 250_000;
const XFB_BYTES: usize = 720 * 576 * 2;
const X_MARGIN: i32 = 32;
const Y_MARGIN: i32 = 24;
const NONE: u32 = u32::MAX;
const CODEC: Adpcm = Adpcm {
    coefficients: [0; 16],
    initial: History {
        predictor_scale: 4,
        previous: [0; 2],
    },
    loop_history: None,
    gain: 0,
};

#[repr(align(32))]
struct Aligned<T>(T);

const fn input() -> [u8; BACKING_BYTES] {
    let mut data = [0x78; BACKING_BYTES];
    let mut block = 0;
    while block < BACKING_BYTES / BLOCK_BYTES {
        let offset = block * BLOCK_BYTES;
        if block < BLOCKS {
            data[offset] = 4 + (block % 4) as u8;
            let mut sample = 0;
            while sample < BLOCK_SAMPLES {
                let high = ((5 * sample + 3 * block + 1) & 15) as u8;
                let low = ((5 * (sample + 1) + 3 * block + 1) & 15) as u8;
                data[offset + 1 + sample / 2] = (high << 4) | low;
                sample += 2;
            }
        } else {
            data[offset] = 0x0c;
        }
        block += 1;
    }
    data
}

static INPUT: Aligned<[u8; BACKING_BYTES]> = Aligned(input());
static mut XFB: Aligned<[u8; XFB_BYTES]> = Aligned([0; XFB_BYTES]);

#[used]
#[unsafe(no_mangle)]
static mut ADPCM_GUARD_BANKS: [[u8; BANK_BYTES]; BANKS] = [[0; BANK_BYTES]; BANKS];

#[used]
#[unsafe(no_mangle)]
static mut ADPCM_GUARD_RESULT: [u32; 12] = [0; 12];

#[used]
#[unsafe(no_mangle)]
static mut ADPCM_GUARD_XFB_INFO: [u32; 4] = [0; 4];

struct Engine {
    voices: Voices<'static>,
    image: Option<ParameterBlock>,
}

struct EngineSlot(UnsafeCell<Option<Engine>>);

// SAFETY: Before attachment the owner writes the slot once; after attachment
// the ANSND runtime serializes the only accesses from its DSP callback.
unsafe impl Sync for EngineSlot {}

static ENGINE: EngineSlot = EngineSlot(UnsafeCell::new(None));
static CALLBACK_FAILED: AtomicBool = AtomicBool::new(false);
static CAPTURED: AtomicU32 = AtomicU32::new(0);
static FINISHED: AtomicU32 = AtomicU32::new(0);
static LEADING_SILENT: AtomicU32 = AtomicU32::new(0);

struct ResultState {
    status: u32,
    negatives: u32,
    started: bool,
    retired: bool,
    oracle_frames: u32,
    mismatch: u32,
}

impl ResultState {
    const fn new(status: u32) -> Self {
        Self {
            status,
            negatives: 0,
            started: false,
            retired: false,
            oracle_frames: 0,
            mismatch: NONE,
        }
    }

    fn words(&self) -> [u32; 12] {
        [
            0x41444744,
            self.status,
            self.negatives,
            LOGICAL_BYTES as u32,
            BACKING_BYTES as u32,
            self.started.into(),
            CAPTURED.load(Ordering::Acquire),
            FINISHED.load(Ordering::Acquire),
            self.oracle_frames,
            self.retired.into(),
            self.mismatch,
            LEADING_SILENT.load(Ordering::Relaxed),
        ]
    }
}

fn source(data: &'static [u8]) -> Result<Samples<'static>, Error> {
    Samples::new(data, Format::Adpcm, LOGICAL_FRAMES as u32)
}

fn build_image(samples: Samples<'static>, location: Location) -> Result<Engine, Error> {
    let mut voices = Voices::new(OUTPUT);
    let id = voices.allocate()?;
    if id != 0 {
        return Err(Error::InvalidId);
    }
    voices.configure(
        id,
        Config {
            samples,
            start: 0,
            loop_region: None,
            rate: SAMPLE_RATE,
            pitch: 1.0,
            volume: [0.5, 0.25],
        },
    )?;
    // This starts only the host-side voice state. It cannot access the DSP.
    voices.start(id, false)?;
    let image = voices.adpcm_addresses(id, location, &CODEC)?;
    Ok(Engine {
        voices,
        image: Some(image),
    })
}

fn check_negative_cases() -> u32 {
    #[cfg(not(gamecube))]
    let (full, short_range) = (
        Location::Wii(ogc_core::mem_virtual_to_physical(INPUT.0.as_ptr() as usize)),
        Location::Wii(0x0180_0000 - LOGICAL_BYTES as u32),
    );
    #[cfg(gamecube)]
    let (full, short_range) = (
        Location::GameCube {
            address: 0x4000,
            base: 0x4000,
            limit: 0x4000 + BACKING_BYTES as u32,
        },
        Location::GameCube {
            address: 0x4000,
            base: 0x4000,
            limit: 0x4000 + LOGICAL_BYTES as u32,
        },
    );

    // The deliberately truncated slices describe the same safe static body,
    // but neither is admissible for (and neither reaches) real playback.
    let missing = source(&INPUT.0[..LOGICAL_BYTES]).is_ok_and(|samples| {
        samples.bytes().len() == LOGICAL_BYTES
            && matches!(samples.resident_bytes(), Err(Error::InvalidBuffer))
            && matches!(build_image(samples, full), Err(Error::InvalidBuffer))
    });
    let short = source(&INPUT.0[..LOGICAL_BYTES + BLOCK_BYTES - 1]).is_ok_and(|samples| {
        samples.bytes().len() == LOGICAL_BYTES
            && matches!(samples.resident_bytes(), Err(Error::InvalidBuffer))
            && matches!(build_image(samples, full), Err(Error::InvalidBuffer))
    });
    let range = source(&INPUT.0).is_ok_and(|samples| {
        matches!(build_image(samples, short_range), Err(Error::InvalidBuffer))
    });
    u32::from(missing) | (u32::from(short) << 1) | (u32::from(range) << 2)
}

fn checked_storage(samples: Samples<'static>) -> bool {
    samples.bytes().len() == LOGICAL_BYTES
        && INPUT.0.as_ptr() as usize & 31 == 0
        && samples.resident_bytes().is_ok_and(|resident| {
            resident.as_ptr() == INPUT.0.as_ptr() && resident.len() == LOGICAL_BYTES + BLOCK_BYTES
        })
        && INPUT.0[LOGICAL_BYTES..]
            .as_chunks::<BLOCK_BYTES>()
            .0
            .iter()
            .all(|block| *block == [0x0c, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78])
}

fn wait(mut ready: impl FnMut() -> bool) -> bool {
    let start = system::time();
    loop {
        if ready() {
            return true;
        }
        if system::time().wrapping_sub(start) >= TIME_LIMIT {
            return false;
        }
        spin_loop();
    }
}

fn wait_runtime(mut step: impl FnMut() -> Result<(), Fault>) -> bool {
    let mut success = false;
    wait(|| match step() {
        Ok(()) => {
            success = true;
            true
        }
        Err(Fault::NotReady | Fault::MailTimeout) => false,
        Err(_) => true,
    }) && success
}

fn mapped_input() -> Option<Location> {
    let pointer = INPUT.0.as_ptr();
    let mram = ogc_core::mem_virtual_to_physical(pointer as usize);
    let length = BACKING_BYTES as u32;
    // SAFETY: The aligned static fixture stays live and the flush covers the
    // entire backing allocation, including every initialized guard byte.
    unsafe { ogc_cache::dc_flush_range(pointer.cast(), length) };

    #[cfg(not(gamecube))]
    {
        Some(Location::Wii(mram))
    }
    #[cfg(gamecube)]
    {
        static mut ARAM_LENGTHS: [u32; 2] = [0; 2];
        let base = ogc_aram::init((&raw mut ARAM_LENGTHS).cast(), 2);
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
        ogc_aram::start_dma_write(mram, address, length);
        wait(|| ogc_aram::get_dma_status() == 0).then_some(Location::GameCube {
            address,
            base,
            limit,
        })
    }
}

fn voices(blocks: &mut [ParameterBlock; 48]) {
    // SAFETY: ANSND serializes this callback. Main does not access the engine
    // after installing it.
    let Some(engine) = (unsafe { &mut *ENGINE.0.get() }).as_mut() else {
        CALLBACK_FAILED.store(true, Ordering::Release);
        return;
    };
    if let Some(image) = engine.image.take() {
        blocks[0] = image;
    }
    match engine.voices.prepare_cycle(0, &mut blocks[0]) {
        Ok(true) => {
            FINISHED.fetch_add(1, Ordering::Release);
        }
        Ok(false) => {}
        Err(_) => CALLBACK_FAILED.store(true, Ordering::Release),
    }
}

fn postmix(bank: &mut [u8; BANK_BYTES]) {
    let index = CAPTURED.load(Ordering::Relaxed) as usize;
    if index >= BANKS {
        return;
    }
    if index == 0 && bank.iter().all(|&byte| byte == 0) {
        LEADING_SILENT.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // SAFETY: Only this serialized callback writes the next capture bank.
    // Main observes the bytes only after successful retirement.
    unsafe {
        let destination = (&raw mut ADPCM_GUARD_BANKS)
            .cast::<[u8; BANK_BYTES]>()
            .add(index);
        copy_nonoverlapping(bank, destination, 1);
    }
    CAPTURED.store((index + 1) as u32, Ordering::Release);
}

fn expected_frame(frame: usize) -> (i16, i16) {
    if frame >= LOGICAL_FRAMES {
        return (0, 0);
    }
    let block = frame / BLOCK_SAMPLES;
    let index = frame % BLOCK_SAMPLES;
    let nibble = ((5 * index + 3 * block + 1) % 16) as i16;
    let signed = if nibble >= 8 { nibble - 16 } else { nibble };
    let sample = signed * (1 << (4 + block % 4));
    (sample / 4, sample / 2)
}

fn check_pcm(result: &mut ResultState) -> bool {
    let bank_pointer = &raw const ADPCM_GUARD_BANKS;
    // SAFETY: A successful retirement and the published capture count establish
    // that the four initialized raw banks now belong exclusively to the owner.
    let banks = unsafe { &*bank_pointer };
    for (index, bytes) in banks
        .iter()
        .flat_map(|bank| bank.as_chunks::<4>().0.iter())
        .enumerate()
    {
        let observed = (
            i16::from_be_bytes([bytes[0], bytes[1]]),
            i16::from_be_bytes([bytes[2], bytes[3]]),
        );
        result.oracle_frames += 1;
        if observed != expected_frame(index) && result.mismatch == NONE {
            result.mismatch = index as u32;
        }
    }
    result.mismatch == NONE && result.oracle_frames == 960
}

fn run() -> ResultState {
    let mut result = ResultState::new(4);
    result.negatives = check_negative_cases();
    if result.negatives != 7 {
        return result;
    }
    result.status = 5;
    let Ok(samples) = source(&INPUT.0) else {
        return result;
    };
    if !checked_storage(samples) {
        return result;
    }
    result.status = 6;
    let Some(location) = mapped_input() else {
        return result;
    };
    let Ok(engine) = build_image(samples, location) else {
        return result;
    };
    // SAFETY: The owner has not attached this process's sole DSP task yet.
    unsafe { *ENGINE.0.get() = Some(engine) };
    // SAFETY: One owner controls the runtime. Callbacks are IRQ-safe; the
    // whole backing, all callback state and the optional ARAM stay resident.
    unsafe {
        result.status = 7;
        if runtime::attach(OUTPUT, voices, Some(postmix)).is_err() {
            return result;
        }
        result.started = wait_runtime(|| runtime::start_dma());
        let complete = result.started
            && wait(|| {
                CALLBACK_FAILED.load(Ordering::Acquire)
                    || (CAPTURED.load(Ordering::Acquire) == BANKS as u32
                        && FINISHED.load(Ordering::Acquire) != 0)
            });
        result.retired = wait_runtime(|| runtime::retire());
        if !result.retired {
            result.status = 10;
            return result;
        }
        if !result.started {
            result.status = 8;
            return result;
        }
        if !complete
            || CAPTURED.load(Ordering::Acquire) != BANKS as u32
            || FINISHED.load(Ordering::Acquire) != 1
            || CALLBACK_FAILED.load(Ordering::Acquire)
        {
            result.status = 9;
            return result;
        }
    }
    result.status = if check_pcm(&mut result) { 1 } else { 11 };
    result
}

struct Display {
    info: [u32; 4],
}

struct Screen;

impl fmt::Write for Screen {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        match video::console_write_initialized(text.as_bytes()) {
            Ok(length) if length == text.len() => Ok(()),
            _ => Err(fmt::Error),
        }
    }
}

impl Display {
    fn new() -> Option<Self> {
        video::init();
        // SAFETY: A null destination requests the selected system mode. Copy
        // it before configuring the VI and keep the XFB static.
        let mut mode = unsafe { video::get_preferred_mode(null_mut()).as_ref() }.copied()?;
        let width = i32::from(mode.fb_width);
        let height = i32::from(mode.xfb_height);
        let stride = video::sys::xfb_stride_bytes(mode.fb_width);
        let size = unsafe { video::get_frame_buffer_size(&mut mode) } as usize;
        if width < X_MARGIN * 2 + 48 * 8
            || height < Y_MARGIN * 2 + 12 * 16
            || size == 0
            || size > XFB_BYTES
            || (stride as usize).checked_mul(height as usize)? > size
        {
            return None;
        }
        let address = ogc_core::mem_k0_to_k1((&raw mut XFB) as usize);
        let framebuffer = address as *mut core::ffi::c_void;
        // SAFETY: The uncached, aligned static XFB covers every byte in the
        // checked mode and remains live while selected by VI and console.
        unsafe {
            video::clear_frame_buffer(&mut mode, framebuffer, 0x1080_1080);
            video::configure(&mut mode);
            video::set_next_framebuffer(framebuffer);
            video::console_init_framebuffer(
                &mut mode,
                framebuffer,
                X_MARGIN,
                Y_MARGIN,
                width - X_MARGIN * 2,
                height - Y_MARGIN * 2,
            )
            .ok()?;
        }
        video::set_black(false);
        video::flush();
        if !video::wait_vsync_timeout_us(VIDEO_TIMEOUT_US) {
            return None;
        }
        Some(Self {
            info: [address as u32, width as u32, height as u32, stride],
        })
    }

    fn draw(&self, result: &ResultState) -> bool {
        video::console_clear();
        let heading = if result.status == 1 { "PASS" } else { "FAIL" };
        let [
            _,
            status,
            negative,
            logical,
            backing,
            started,
            banks,
            finished,
            frames,
            retired,
            bad,
            _,
        ] = result.words();
        if fmt::write(
            &mut Screen,
            format_args!(
                concat!(
                    "ANSND ADPCM GUARD: {}\n\n",
                    "Status: {}\n",
                    "Padding checks: {:#04x} / 0x07\n",
                    "Encoded bytes: {} logical, {} backing\n",
                    "Started: {}   Retired: {}\n",
                    "Captured banks: {} / 4\n",
                    "FINISHED events: {} / 1\n",
                    "PCM frames checked: {} / 960\n",
                    "Guard output: {}\n",
                ),
                heading,
                status,
                negative,
                logical,
                backing,
                started,
                retired,
                banks,
                finished,
                frames,
                if frames == 960 && bad == NONE {
                    "NONE"
                } else {
                    "UNVERIFIED OR BAD"
                },
            ),
        )
        .is_err()
        {
            return false;
        }
        video::wait_vsync_timeout_us(VIDEO_TIMEOUT_US)
    }
}

fn publish(result: &ResultState, framebuffer: [u32; 4]) {
    // SAFETY: Only the owner writes these static report objects, before the
    // terminal observation point.
    unsafe {
        (&raw mut ADPCM_GUARD_RESULT).write_volatile(result.words());
        (&raw mut ADPCM_GUARD_XFB_INFO).write_volatile(framebuffer);
    }
    system::report(format_args!("ANSND_ADPCM_GUARD {:?}\n", result.words()));
    adpcm_guard_complete();
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    if system::init_checked().is_err() {
        publish(&ResultState::new(2), [0; 4]);
        return 2;
    }
    let Some(display) = Display::new() else {
        publish(&ResultState::new(3), [0; 4]);
        return 3;
    };
    let mut result = run();
    let shown = display.draw(&result);
    if !shown {
        result.status = 12;
        let _ = display.draw(&result);
    }
    publish(&result, if shown { display.info } else { [0; 4] });
    let start = system::time();
    while system::time().wrapping_sub(start) < DISPLAY_HOLD {
        if !video::wait_vsync_timeout_us(VIDEO_TIMEOUT_US) {
            break;
        }
    }
    if result.status == 1 {
        0
    } else {
        result.status as i32
    }
}

#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn adpcm_guard_complete() {
    black_box(&raw const ADPCM_GUARD_RESULT);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    publish(&ResultState::new(13), [0; 4]);
    system::exit(13)
}
