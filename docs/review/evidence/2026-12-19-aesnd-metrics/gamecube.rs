#![no_std]
#![no_main]

extern crate ogc_sys;

#[path = "../../../crates/media/aesnd-sys/src/process_cycle.rs"]
mod process_cycle;

use process_cycle::ProcessCycle;

#[used]
#[unsafe(no_mangle)]
static mut STARTUP_RESULT: [u32; 33] = [0; 33];

#[unsafe(no_mangle)]
extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mut words = [0; 33];
    if !cfg!(gamecube) {
        finish(words);
    }
    words[0] = 0x4145_534e;
    let ticks = [
        0,
        20,
        40,
        41,
        60,
        61,
        60750,
        81000,
        121500,
        1019215933,
        679477289,
        260919263232,
        173946175488,
        4611686018427387904,
        9223372036854775808,
        18446744073709551615,
    ];
    for (index, value) in ticks.into_iter().enumerate() {
        let start = core::hint::black_box(u64::MAX - 7);
        let mut cycle = ProcessCycle::new();
        cycle.task_ready();
        if !cycle.is_ready() || !cycle.begin(start) || !cycle.is_active() {
            finish(words);
        }
        cycle.request_output();
        if !cycle.output_requested() || !cycle.complete(start.wrapping_add(core::hint::black_box(value))) {
            finish(words);
        }
        words[1 + 2 * index] = cycle.process_time();
        words[2 + 2 * index] = cycle.process_usage().to_bits();
        cycle.task_done();
        cycle.idle();
    }
    finish(words)
}

fn finish(words: [u32; 33]) -> ! {
    // The entry thread is the only writer; the debugger reads at completion.
    unsafe { core::ptr::write_volatile(&raw mut STARTUP_RESULT, words) };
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
    finish([0; 33])
}
