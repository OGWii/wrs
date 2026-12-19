#![no_std]
#![no_main]

use ansnd::dsp::{Adpcm, History, Location, ParameterBlock};
use ansnd::{Config, Error, Format, Output, Samples, Voices};
extern crate ogc_sys;

const RAW: u32 = if cfg!(gamecube) { 0x4200 } else { 0x1000_4000 };
const OUT: Output = if cfg!(gamecube) {
    Output::GameCube48
} else {
    Output::Wii48
};
const COEFS: [i16; 16] = [2048, -2048, 1, -2, 3, -4, 5, -6, 7, -8, 9, -10, 11, -12, 32767, -32768];
const INIT: History = History { predictor_scale: 0x12, previous: [321, -456] };
const LOOP: History = History { predictor_scale: 0x43, previous: [-789, 987] };
static FRAME_DATA: [u8; 16] = [0; 16];

#[used]
#[unsafe(no_mangle)]
static mut STARTUP_RESULT: [u32; 37] = [0; 37];

fn location(address: u32, limit: u32) -> Location {
    if cfg!(gamecube) {
        Location::GameCube { address, base: 0x4000, limit }
    } else {
        Location::Wii(address)
    }
}

fn w(block: &ParameterBlock, index: usize) -> u32 {
    let data = block.bytes();
    u32::from(u16::from_be_bytes([data[2 * index], data[2 * index + 1]]))
}

fn addr(block: &ParameterBlock, index: usize) -> u32 {
    (w(block, index) << 16) | w(block, index + 1)
}

fn new_voice(samples: Samples<'static>, start: u32, region: Option<(u32, u32)>) -> Voices<'static> {
    let mut voices = Voices::new(OUT);
    assert_eq!(voices.allocate().ok(), Some(0));
    let config = Config { samples, start, loop_region: region, rate: 48_000, pitch: 1.0, volume: [0.5, -0.5] };
    assert_eq!(voices.configure(0, config), Ok(()));
    voices
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let raw = core::hint::black_box(RAW);
    let loop_codec = Adpcm { coefficients: COEFS, initial: INIT, loop_history: Some(LOOP), gain: 0x0456 };
    let unloop_codec = Adpcm { loop_history: None, ..loop_codec };
    let loop_voice = new_voice(Samples::new(&FRAME_DATA, Format::Adpcm, 28).unwrap(), 13, Some((14, 27)));
    let one_frame = new_voice(Samples::new(&FRAME_DATA, Format::Adpcm, 14).unwrap(), 0, None);
    let partial = new_voice(Samples::new(&FRAME_DATA, Format::Adpcm, 15).unwrap(), 14, None);
    let wrong_interval = new_voice(Samples::new(&FRAME_DATA, Format::Adpcm, 28).unwrap(), 27, Some((14, 27)));
    let pcm = new_voice(Samples::new(&FRAME_DATA, Format::Mono16Be, 8).unwrap(), 0, None);
    let exact_limit = raw + 16;
    let loc = location(raw, exact_limit);
    let l = loop_voice.adpcm_addresses(0, loc, &loop_codec).unwrap();
    let u = one_frame.adpcm_addresses(0, loc, &unloop_codec).unwrap();
    let p = partial.adpcm_addresses(0, loc, &unloop_codec).unwrap();
    let bad = |result| matches!(result, Err(Error::InvalidBuffer));
    let wrong_platform = if cfg!(gamecube) {
        Location::Wii(0x4000)
    } else {
        Location::GameCube { address: 0x4200, base: 0x4000, limit: 0x4400 }
    };
    let short = if cfg!(gamecube) { location(raw, raw + 15) } else { location(0x13ff_fff1, 0) };
    let guards = u32::from(bad(loop_voice.adpcm_addresses(0, loc, &unloop_codec)))
        | (u32::from(bad(one_frame.adpcm_addresses(0, loc, &loop_codec))) << 1)
        | (u32::from(bad(pcm.adpcm_addresses(0, loc, &unloop_codec))) << 2)
        | (u32::from(bad(wrong_interval.adpcm_addresses(0, loc, &loop_codec))) << 3)
        | (u32::from(bad(loop_voice.adpcm_addresses(0, wrong_platform, &loop_codec))) << 4)
        | (u32::from(bad(loop_voice.adpcm_addresses(0, short, &loop_codec))) << 5)
        | (u32::from(matches!(Samples::new(&FRAME_DATA[..8], Format::Adpcm, 15), Err(Error::InvalidBuffer))) << 6);

    let mut result = [0; 37];
    result[..21].copy_from_slice(&[
        0x414e_534e, size_of::<ParameterBlock>() as u32, align_of::<ParameterBlock>() as u32,
        addr(&l, 0x2d), addr(&l, 0x2f), addr(&l, 0x31), addr(&l, 0x3b),
        w(&l, 0x33), w(&l, 0x34), w(&l, 0x35), w(&l, 0x3d), w(&l, 0x3e), w(&l, 0x3f),
        w(&l, 0x36), w(&l, 0x2c), w(&l, 0x26), addr(&u, 0x2f), addr(&u, 0x31),
        addr(&p, 0x2f), addr(&p, 0x31), guards,
    ]);
    for (index, value) in result[21..].iter_mut().enumerate() {
        *value = w(&l, 0x10 + index);
    }
    finish(result)
}

fn finish(words: [u32; 37]) -> ! {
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
    let mut failed = [0; 37];
    failed[0] = 0x5041_4e49;
    finish(failed)
}
