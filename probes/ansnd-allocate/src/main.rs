#![no_std]
#![no_main]

use ansnd::{Config, Error, Format, Output, Samples, Voices};
use core::hint::spin_loop;
extern crate ogc_sys;

const WORDS: usize = 58;
const FULL: u32 = u32::MAX - 1;
const LOW: usize = 4;
const HIGH: usize = 35;

#[used]
#[unsafe(no_mangle)]
static mut ANSND_ALLOCATE_RESULT: [u32; WORDS] = [0; WORDS];

fn outcome(result: Result<usize, Error>) -> u32 {
    match result {
        Ok(id) => id as u32,
        Err(Error::Full) => FULL,
        Err(_) => u32::MAX,
    }
}

fn probe_allocate() -> [u32; WORDS] {
    let mut voices = Voices::new(Output::Wii48);
    let mut report = [0; WORDS];

    report[0] = 0x414c_4c43;
    for id in &mut report[1..49] {
        *id = outcome(voices.allocate());
    }
    report[49] = outcome(voices.allocate());

    let samples = Samples::new(&[0; 8], Format::Mono16Be, 4).unwrap();
    let config = Config {
        samples,
        start: 0,
        loop_region: None,
        rate: 48_000,
        pitch: 1.0,
        volume: [0.5, 0.5],
    };
    voices.configure(HIGH, config).unwrap();
    voices.deallocate(HIGH).unwrap();
    voices.deallocate(LOW).unwrap();
    report[50] = outcome(voices.allocate());

    // The lower slot is still retiring when the higher one is released.
    voices.complete_erase(HIGH).unwrap();
    report[51] = outcome(voices.allocate());
    report[52] = matches!(voices.start(HIGH, false), Err(Error::NotConfigured)).into();
    report[53] = outcome(voices.allocate());

    // The release order differs from the order in which both free slots are selected.
    voices.deallocate(HIGH).unwrap();
    voices.complete_erase(HIGH).unwrap();
    voices.complete_erase(LOW).unwrap();
    report[54] = outcome(voices.allocate());
    report[55] = outcome(voices.allocate());
    report[56] = outcome(voices.allocate());
    report[57] = matches!(voices.start(LOW, false), Err(Error::NotConfigured)).into();
    report
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    finish(probe_allocate())
}

fn finish(words: [u32; WORDS]) -> ! {
    // SAFETY: Main is the only writer. The debugger reads the record once stopped.
    unsafe { core::ptr::write_volatile(&raw mut ANSND_ALLOCATE_RESULT, words) };
    ansnd_allocate_complete()
}

#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn ansnd_allocate_complete() -> ! {
    loop {
        spin_loop();
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    let mut report = [0; WORDS];
    report[0] = 0x5041_4e49;
    finish(report)
}
