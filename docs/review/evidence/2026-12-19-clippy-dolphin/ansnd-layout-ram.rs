#![no_std]
#![no_main]

use ansnd::dsp::{Location, ParameterBlock};
use ansnd::{Config, Error, Format, Output, Samples, Voices};
extern crate ogc_sys;

#[used]
#[unsafe(no_mangle)]
static mut ANSND_PROBE_RESULT: [u32; 10] = [0; 10];

fn address(block: &ParameterBlock, word: usize) -> u32 {
    u32::from_be_bytes(block.bytes()[2 * word..2 * word + 4].try_into().unwrap())
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mut voices = Voices::new(Output::Wii48);
    let id = voices.allocate().unwrap();
    let buffer = [0_u8; 32];
    let samples = Samples::new(&buffer, Format::Stereo16Be, 8).unwrap();
    voices
        .configure(
            id,
            Config {
                samples,
                start: 2,
                loop_region: Some((3, 6)),
                rate: 32_000,
                pitch: 1.0,
                volume: [0.5, -0.5],
            },
        )
        .unwrap();
    let raw = core::hint::black_box(0x4000);
    let mut image = voices.pcm_addresses(id, Location::Wii(raw)).unwrap();
    let positions = [
        address(&image, 0x2d),
        address(&image, 0x2f),
        address(&image, 0x31),
        address(&image, 0x3b),
    ];
    let valid_gain = address(&image, 0x20);
    let rejected = matches!(
        voices.pcm_addresses(id, Location::Wii(raw + 1)),
        Err(Error::InvalidBuffer)
    ) && matches!(
        voices.pcm_addresses(id, Location::Wii(0x017f_fff0)),
        Err(Error::InvalidBuffer)
    ) && matches!(
        voices.retarget_output(Output::GameCube48),
        Err(Error::InvalidRate)
    );
    voices.retarget_output(Output::Wii32).unwrap();
    voices.update_mix(id, &mut image).unwrap();
    let stable = positions
        == [
            address(&image, 0x2d),
            address(&image, 0x2f),
            address(&image, 0x31),
            address(&image, 0x3b),
        ];
    finish([
        0x414e534e,
        size_of::<ParameterBlock>() as u32,
        align_of::<ParameterBlock>() as u32,
        positions[0],
        positions[1],
        positions[2],
        positions[3],
        valid_gain,
        rejected.into(),
        stable.into(),
    ])
}

fn finish(words: [u32; 10]) -> ! {
    // SAFETY: Only the application entry thread writes this static before the host reads it.
    unsafe { core::ptr::write_volatile(&raw mut ANSND_PROBE_RESULT, words) };
    ansnd_probe_complete()
}

#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn ansnd_probe_complete() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    let mut words = [0; 10];
    words[0] = 0x50414e49;
    finish(words)
}
