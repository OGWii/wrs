#![cfg_attr(target_arch = "powerpc", no_std)]
#![cfg_attr(target_arch = "powerpc", no_main)]

#[cfg(not(target_arch = "powerpc"))]
fn main() {}

#[cfg(target_arch = "powerpc")]
#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[cfg(target_arch = "powerpc")]
const PROBE_HEAP_SIZE: usize = 64 * 1024;

#[cfg(target_arch = "powerpc")]
static mut PROBE_HEAP: [u8; PROBE_HEAP_SIZE] = [0; PROBE_HEAP_SIZE];

#[cfg(target_arch = "powerpc")]
#[unsafe(export_name = "main")]
pub extern "C" fn keyboard_led_owner_main(_: i32, _: *mut *mut u8) -> i32 {
    let mask = wiikeyboard_sys::dolphin_keyboard_led_owner_probe();
    for (i, name) in [
        "set_failure_next_toggle",
        "toggle_failure_other_leds",
        "clear_failure_next_toggle",
        "negative_status_mapping",
        "absent_owner_no_request",
        "flash_clear_failure_keeps_desired_off",
        "fresh_owner_zero",
    ]
    .into_iter()
    .enumerate()
    {
        ogc_system::report(format_args!(
            "KEYBOARD_LED_OWNER {name}={}\n",
            mask & (1 << i) != 0
        ));
    }
    ogc_system::report(format_args!("KEYBOARD_LED_OWNER_RESULT mask={mask:x}\n"));
    // The standalone probe owns this region. The event FIFO allocates from it.
    let heap = unsafe {
        ALLOC.initialize_region(core::ptr::addr_of_mut!(PROBE_HEAP).cast(), PROBE_HEAP_SIZE)
    };
    if let Err(error) = heap {
        ogc_system::report(format_args!(
            "KEYBOARD_LOCK_DISPATCH_HEAP error={error:?}\n"
        ));
        return 1;
    }
    ogc_system::report(format_args!("KEYBOARD_LOCK_DISPATCH_HEAP ready\n"));
    let (edges, diagnostics) = wiikeyboard_sys::dolphin_keyboard_lock_dispatch_probe();
    for (i, name) in [
        "negative_report_recorded",
        "control_preserves_failure",
        "positive_preserves_failure",
        "close_status_unchanged",
    ]
    .into_iter()
    .enumerate()
    {
        ogc_system::report(format_args!(
            "KEYBOARD_LOCK_DISPATCH_DIAGNOSTIC {name}={}\n",
            diagnostics & (1 << i) != 0
        ));
    }
    ogc_system::report(format_args!(
        "KEYBOARD_LOCK_DISPATCH_DIAGNOSTICS_RESULT mask={diagnostics:x}\n"
    ));
    for (i, name) in ["us", "fr", "us_swapctrlcaps"].into_iter().enumerate() {
        let layout = (edges >> (16 * i)) & 0xffff;
        ogc_system::report(format_args!("KEYBOARD_LOCK_DISPATCH {name}={layout:04x}\n"));
    }
    ogc_system::report(format_args!(
        "KEYBOARD_LOCK_DISPATCH_RESULT mask={edges:012x}\n"
    ));
    let (press, release, controls, clean) =
        wiikeyboard_sys::dolphin_keyboard_unmapped_usage_probe();
    ogc_system::report(format_args!(
        "KEYBOARD_UNMAPPED_RESULT press_nul={press} release_no_byte={release} controls={controls} clean={clean}\n"
    ));
    let (jp_press, jp_release, jp_controls, jp_clean) =
        wiikeyboard_sys::dolphin_keyboard_japanese_symbols_probe();
    ogc_system::report(format_args!(
        "KEYBOARD_JAPANESE_RESULT press_byte={jp_press} release_no_byte={jp_release} controls={jp_controls} clean={jp_clean}\n"
    ));
    let (de_press, de_release, de_controls, de_clean) =
        wiikeyboard_sys::dolphin_keyboard_german_caps_probe();
    ogc_system::report(format_args!(
        "KEYBOARD_GERMAN_CAPS_RESULT press_byte={de_press} release_no_byte={de_release} controls={de_controls} clean={de_clean}\n"
    ));
    let (it_press, it_release, it_controls, it_clean) =
        wiikeyboard_sys::dolphin_keyboard_italian_caps_probe();
    ogc_system::report(format_args!(
        "KEYBOARD_ITALIAN_CAPS_RESULT press_byte={it_press} release_no_byte={it_release} controls={it_controls} clean={it_clean}\n"
    ));
    let (en_press, en_release, en_controls, en_compose, en_clean) =
        wiikeyboard_sys::dolphin_keyboard_english_void_probe();
    ogc_system::report(format_args!(
        "KEYBOARD_ENGLISH_VOID_RESULT press_byte={en_press} release_no_byte={en_release} controls={en_controls} compose={en_compose} clean={en_clean}\n"
    ));
    let (iso_press, iso_release, iso_controls, iso_compose, iso_clean) =
        wiikeyboard_sys::dolphin_keyboard_us_iso_void_probe();
    ogc_system::report(format_args!(
        "KEYBOARD_US_ISO_VOID_RESULT press_byte={iso_press} release_no_byte={iso_release} controls={iso_controls} compose={iso_compose} clean={iso_clean}\n"
    ));
    let (scan_press, scan_release, scan_controls, scan_compose, scan_clean) =
        wiikeyboard_sys::dolphin_keyboard_english_scan_void_probe();
    ogc_system::report(format_args!(
        "KEYBOARD_ENGLISH_SCAN_VOID_RESULT press_byte={scan_press} release_no_byte={scan_release} controls={scan_controls} compose={scan_compose} clean={scan_clean}\n"
    ));
    let (held_reports, held_press, held_release, held_clean) =
        wiikeyboard_sys::dolphin_keyboard_english_held_identity_probe();
    ogc_system::report(format_args!(
        "KEYBOARD_ENGLISH_HELD_IDENTITY_RESULT reports={held_reports} press={held_press} release={held_release} clean={held_clean}\n"
    ));
    i32::from(
        mask != 0x7f
            || edges != 0xffff_ffff_ffff
            || diagnostics != 0xf
            || (press, release, controls, clean) != (144, 144, 116, true)
            || (jp_press, jp_release, jp_controls, jp_clean) != (48, 48, 68, true)
            || (de_press, de_release, de_controls, de_clean) != (72, 72, 468, true)
            || (it_press, it_release, it_controls, it_clean) != (36, 36, 684, true)
            || (en_press, en_release, en_controls, en_compose, en_clean) != (28, 28, 41, 336, true)
            || (iso_press, iso_release, iso_controls, iso_compose, iso_clean)
                != (12, 12, 12, 144, true)
            || (
                scan_press,
                scan_release,
                scan_controls,
                scan_compose,
                scan_clean,
            ) != (826, 826, 1662, 336, true)
            || (held_reports, held_press, held_release, held_clean) != (231, 343, 343, true),
    )
}

#[cfg(target_arch = "powerpc")]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("KEYBOARD_LOCK_DISPATCH_PANIC {info}\n"));
    loop {
        core::hint::spin_loop();
    }
}
