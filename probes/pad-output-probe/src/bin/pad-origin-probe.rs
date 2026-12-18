#![no_std]
#![no_main]
use ogc_input_sys as pad;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    ogc_system::init();
    let mask = pad::pad_diagnostic_origin_reset();
    let labels = [
        "merge_and_mask",
        "active_not_replaced",
        "named_origin",
        "xpatch_single_owner",
        "ready_before_advancing",
        "failure_advances_without_enable",
        "refusal_requeues_then_advances",
        "disabled_late_update_ignored",
        "enabled_update_only",
    ];
    for (bit, label) in labels.into_iter().enumerate() {
        let passed = mask & (1 << bit) != 0;
        ogc_system::report(format_args!("PAD_ORIGIN_CHECK {label}={passed}\n"));
    }
    ogc_system::report(format_args!("PAD_ORIGIN_RESULT mask={mask:x}\n"));
    i32::from(mask != 0x1ff)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("PAD_ORIGIN_PANIC {info}\n"));
    loop {
        core::hint::spin_loop()
    }
}
