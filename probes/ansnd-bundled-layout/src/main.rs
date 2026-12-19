#![no_std]
#![no_main]

use ansnd::dsp::task::{Layout, mixer_program};
use ansnd::{Error, Output};
use core::hint::spin_loop;
extern crate ogc_sys;

const WORDS: usize = 24;

#[repr(align(32))]
struct Aligned<const SIZE: usize>([u8; SIZE]);

#[used]
#[unsafe(no_mangle)]
static BUNDLED_WORK: Aligned<8192> = Aligned([0; 8192]);
#[used]
#[unsafe(no_mangle)]
static BUNDLED_BANKS: [Aligned<960>; 2] = [Aligned([0; 960]), Aligned([0; 960])];

#[used]
#[unsafe(no_mangle)]
static mut BUNDLED_LAYOUT_RESULT: [u32; WORDS] = [0; WORDS];

fn rejected(output: Output, work: u32, banks: [u32; 2]) -> u32 {
    matches!(
        Layout::bundled(output, work, banks),
        Err(Error::InvalidBuffer)
    )
    .into()
}

fn probe_bundled() -> [u32; WORDS] {
    let output = Output::Wii48;
    // C libogc's MEM_VIRTUAL_TO_PHYSICAL strips the two segment bits.
    let work = BUNDLED_WORK.0.as_ptr() as u32 & 0x3fff_ffff;
    let banks = BUNDLED_BANKS
        .each_ref()
        .map(|b| b.0.as_ptr() as u32 & 0x3fff_ffff);
    let image = mixer_program();
    let mut result = [0; WORDS];
    result[0] = 0x424c_4159;
    result[1] = image.as_ptr() as u32;
    result[2] = work;
    result[3..5].copy_from_slice(&banks);
    if let Ok(layout) = Layout::bundled(output, work, banks) {
        let (code, byte_count) = layout.program();
        result[5] = code;
        result[6] = byte_count;
    }

    // The negative and exact-endpoint cases verify address validation only.
    // They are not touched, flushed, published or attached to a DSP task.
    result[7] = rejected(output, 0, banks);
    result[8] = rejected(output, work + 1, banks);
    result[9] = rejected(output, work, [0, banks[1]]);
    result[10] = rejected(output, work, [banks[0] + 1, banks[1]]);
    result[11] = rejected(output, work, [banks[0], banks[1] + 1]);
    result[12] = rejected(output, work, [banks[0], banks[0]]);
    result[13] = rejected(output, work, [banks[0], banks[0] + 32]);
    result[14] = rejected(output, work, [work + 32, banks[1]]);
    result[15] = rejected(output, result[1] & 0x3fff_ffff, banks);
    result[16] = rejected(output, work, [banks[0], result[1] & 0x3fff_ffff]);
    result[17] = rejected(output, 0x017f_ffe0, banks);
    result[18] = rejected(output, work, [banks[0], 0x017f_ffe0]);
    result[19] = rejected(output, work, [banks[0], 0x0200_0000]);
    result[20] = rejected(output, 0xffff_ffe0, banks);
    result[21] = Layout::bundled(output, 0x1000_0000, [0x13ff_f880, 0x13ff_fc40])
        .is_ok()
        .into();
    result[22] = rejected(output, work, [banks[0], 0x13ff_fc60]);
    result[23] = rejected(output, 0x13ff_e020, banks);
    result
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    finish(probe_bundled())
}

fn finish(words: [u32; WORDS]) -> ! {
    // SAFETY: Main is the only writer. The host reads the final debugger record.
    unsafe { core::ptr::write_volatile(&raw mut BUNDLED_LAYOUT_RESULT, words) };
    bundled_layout_complete()
}

#[inline(never)]
#[unsafe(no_mangle)]
extern "C" fn bundled_layout_complete() -> ! {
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
