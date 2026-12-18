#![no_std]
#![no_main]

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    let mask = ogc_si_sys::si_diagnostic_completion_anchor();
    for (i, label) in [
        "anchor_before_words",
        "word_tail_canaries",
        "empty_backed_no_read",
    ]
    .into_iter()
    .enumerate()
    {
        let passed = mask & (1 << i) != 0;
        ogc_system::report(format_args!("SI_COMPLETION_ANCHOR {label}={passed}\n"));
    }
    ogc_system::report(format_args!("SI_COMPLETION_ANCHOR_RESULT mask={mask:x}\n"));
    i32::from(mask != 7)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("SI_COMPLETION_ANCHOR_PANIC {info}\n"));
    loop {
        core::hint::spin_loop();
    }
}
