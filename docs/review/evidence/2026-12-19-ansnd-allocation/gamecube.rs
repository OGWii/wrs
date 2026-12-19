#![no_std]
#![no_main]

use ansnd::dsp::Location;
use ansnd::{Config, Error, Format, Output, Samples, Voices};
extern crate ogc_sys;

const COUNT: usize = 48;
const WORDS: usize = 2 * COUNT + 16;

#[used]
#[unsafe(no_mangle)]
static mut STARTUP_RESULT: [u32; WORDS] = [0; WORDS];

fn id(result: Result<usize, Error>) -> u32 {
    match result {
        Ok(id) => id as u32,
        Err(Error::Full) => 0xffff_fffe,
        Err(_) => u32::MAX,
    }
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mut report = [0; WORDS];
    if !cfg!(gamecube) {
        finish(report);
    }
    report[0] = 0x414c_4c43;
    let lower = core::hint::black_box(7);
    let higher = core::hint::black_box(31);
    let mut voices = Voices::new(Output::GameCube48);
    for slot in &mut report[1..=COUNT] {
        *slot = id(voices.allocate());
    }

    let offset = COUNT + 1;
    report[offset] = id(voices.allocate());
    report[offset + 1] = u32::from(voices.complete_erase(lower) == Err(Error::InvalidId));
    let config = Config {
        samples: Samples::new(&[0_u8; 32], Format::Mono16Be, 16).unwrap(),
        start: 2,
        loop_region: None,
        rate: 48_000,
        pitch: 1.0,
        volume: [0.0, 0.0],
    };
    report[offset + 2] = u32::from(voices.configure(lower, config).is_ok());
    report[offset + 3] =
        u32::from(voices.deallocate(lower).is_ok() && voices.deallocate(higher).is_ok());
    report[offset + 4] = id(voices.allocate());
    report[offset + 5] = u32::from(voices.deallocate(lower) == Err(Error::Retiring));
    // No DSP task was started and no callback was registered. The test owns
    // the buffer throughout, so erase completion is safe to report directly.
    report[offset + 6] = u32::from(voices.complete_erase(higher).is_ok());
    report[offset + 7] = id(voices.allocate());
    report[offset + 8] = id(voices.allocate());
    report[offset + 9] = u32::from(voices.complete_erase(lower).is_ok());
    report[offset + 10] = id(voices.allocate());
    let location = Location::GameCube {
        address: 0x4200,
        base: 0x4000,
        limit: 0x4400,
    };
    report[offset + 11] = u32::from(matches!(
        voices.pcm_addresses(lower, location),
        Err(Error::NotConfigured)
    ));
    report[offset + 12] = id(voices.allocate());
    report[offset + 13] = u32::from(
        (0..COUNT)
            .rev()
            .all(|voice| voices.deallocate(voice).is_ok() && voices.complete_erase(voice).is_ok()),
    );

    for slot in &mut report[offset + 14..offset + 14 + COUNT] {
        *slot = id(voices.allocate());
    }
    report[WORDS - 1] = id(voices.allocate());
    finish(report)
}

fn finish(report: [u32; WORDS]) -> ! {
    // SAFETY: The entry thread is the sole writer. The debugger reads after the stop.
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
    let mut failed = [0; WORDS];
    failed[0] = 0x5041_4e49;
    finish(failed)
}
