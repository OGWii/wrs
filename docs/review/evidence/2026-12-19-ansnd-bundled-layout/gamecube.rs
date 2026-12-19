#![no_std]
#![no_main]

use ansnd::dsp::task::{Layout, mixer_program};
use ansnd::{Error, Output};
use ogc_dsp::{DspTask, DspTaskCallback};
extern crate ogc_sys;

const WORK_LEN: usize = 8192;
const BANK_LEN: usize = 960;
#[repr(C, align(32))]
struct Fixture {
    work: [u8; WORK_LEN],
    bank_0: [u8; BANK_LEN],
    bank_1: [u8; BANK_LEN],
}
#[used]
static DMA: Fixture = Fixture {
    work: [0; WORK_LEN],
    bank_0: [0; BANK_LEN],
    bank_1: [0; BANK_LEN],
};

#[used]
#[unsafe(no_mangle)]
static mut STARTUP_RESULT: [u32; 24] = [0; 24];

unsafe extern "C" fn init(_: *mut DspTask) {
    core::hint::black_box(1);
}
unsafe extern "C" fn resume(_: *mut DspTask) {
    core::hint::black_box(2);
}
unsafe extern "C" fn request(_: *mut DspTask) {
    core::hint::black_box(3);
}

fn invalid(result: Result<Layout, Error>) -> u32 {
    u32::from(matches!(result, Err(Error::InvalidBuffer)))
}

fn probe_bundled() -> [u32; 24] {
    let mut out = [0; 24];
    if !cfg!(gamecube) {
        return out;
    }
    let work_v = core::hint::black_box(DMA.work.as_ptr() as u32);
    let bank_v = [
        core::hint::black_box(DMA.bank_0.as_ptr() as u32),
        core::hint::black_box(DMA.bank_1.as_ptr() as u32),
    ];
    let work = work_v & 0x3fff_ffff;
    let banks = bank_v.map(|address| address & 0x3fff_ffff);
    let program_v = mixer_program().as_ptr() as u32;
    let output = Output::GameCube48;
    let layout = Layout::bundled(output, work, banks).unwrap();
    let (code, size) = layout.program();
    let task = layout
        .descriptor(Some(init), Some(resume), Some(request))
        .unwrap();
    let callback = |actual: DspTaskCallback, expected: DspTaskCallback| matches!((actual, expected), (Some(a), Some(b)) if core::ptr::fn_addr_eq(a, b));
    out[..18].copy_from_slice(&[
        0x424e_444c,
        program_v,
        code,
        size,
        work_v,
        bank_v[0],
        bank_v[1],
        task.iram_maddr as u32,
        task.iram_len,
        task.iram_addr,
        task.dram_maddr as u32,
        task.dram_len,
        task.dram_addr,
        u32::from(task.init_vec),
        u32::from(task.resume_vec),
        u32::from(
            callback(task.init_cb, Some(init))
                && callback(task.res_cb, Some(resume))
                && callback(task.req_cb, Some(request)),
        ),
        u32::from(
            task.state.read() == 0
                && task.prio.read() == 0
                && task.flags.read() == 0
                && task.next.is_null()
                && task.prev.is_null()
                && task.done_cb.is_none(),
        ),
        u32::from(
            matches!(
                layout.descriptor(None, Some(resume), Some(request)),
                Err(Error::InvalidBuffer)
            ) && matches!(
                layout.descriptor(Some(init), None, Some(request)),
                Err(Error::InvalidBuffer)
            ) && matches!(
                layout.descriptor(Some(init), Some(resume), None),
                Err(Error::InvalidBuffer)
            ),
        ),
    ]);
    out[18] = invalid(Layout::bundled(output, code, banks))
        | (invalid(Layout::bundled(output, work, [code + size - 32, banks[1]])) << 1)
        | (invalid(Layout::bundled(output, work, [banks[0], banks[0] + 32])) << 2)
        | (invalid(Layout::bundled(output, work, [work + 32, banks[1]])) << 3);
    out[19] = invalid(Layout::bundled(output, 0, banks))
        | (invalid(Layout::bundled(output, work + 1, banks)) << 1)
        | (invalid(Layout::bundled(output, work, [banks[0], banks[1] + 1])) << 2)
        | (invalid(Layout::bundled(output, work, [0, banks[1]])) << 3);
    out[20] = invalid(Layout::bundled(output, 0x017f_e020, banks))
        | (invalid(Layout::bundled(output, work, [0x017f_fca0, banks[1]])) << 1)
        | (invalid(Layout::bundled(output, 0xffff_ffe0, banks)) << 2)
        | (invalid(Layout::bundled(output, work, [0xffff_ffe0, banks[1]])) << 3);
    out[21] = invalid(Layout::bundled(output, 0x1000_0000, banks))
        | (invalid(Layout::bundled(output, work, [0x1000_0000, banks[1]])) << 1)
        | (invalid(Layout::bundled(output, 0x0180_0000, banks)) << 2);
    out[22] = u32::from(Layout::bundled(output, 0x017f_e000, banks).is_ok())
        | (u32::from(Layout::bundled(output, work, [0x017f_fc40, banks[1]]).is_ok()) << 1);
    out[23] = (banks[0] - work == WORK_LEN as u32 && banks[1] - banks[0] == BANK_LEN as u32).into();
    out
}

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    finish(probe_bundled())
}

fn finish(report: [u32; 24]) -> ! {
    // SAFETY: Main is the sole writer; the debugger reads only after the stop.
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
    let mut failed = [0; 24];
    failed[0] = 0x5041_4e49;
    finish(failed)
}
