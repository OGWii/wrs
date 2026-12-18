#![no_std]
#![no_main]
use ogc_input_sys as pad;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();
const START: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

fn fold(hash: u64, values: [u8; 6], err: i8) -> u64 {
    let [x, y, u, v, l, r] = values;
    let sample = pad::PadStatus {
        button: 0xa055,
        stick_x: x as i8,
        stick_y: y as i8,
        substick_x: u as i8,
        substick_y: v as i8,
        trigger_l: l,
        trigger_r: r,
        analog_a: 0x7e,
        analog_b: 0xaa,
        err,
    };
    let mut slots = [sample; 4];
    for (index, slot) in slots.iter_mut().enumerate().skip(1) {
        slot.err = -(index as i8);
    }
    // SAFETY: The whole four-slot array is initialized, aligned, writable and exclusive.
    unsafe { pad::pad_clamp(slots.as_mut_ptr()) };
    slots.into_iter().fold(hash, |hash, slot| {
        [
            (slot.button >> 8) as u8,
            slot.button as u8,
            slot.stick_x as u8,
            slot.stick_y as u8,
            slot.substick_x as u8,
            slot.substick_y as u8,
            slot.trigger_l,
            slot.trigger_r,
            slot.analog_a,
            slot.analog_b,
            slot.err as u8,
        ]
        .into_iter()
        .fold(hash, |h, b| (h ^ u64::from(b)).wrapping_mul(PRIME))
    })
}

fn matches_c_for_multiple_healthy_channels() -> bool {
    #[repr(align(2))]
    struct Backing([u8; 48]);
    let mut data = Backing([
        0xa0, 0x55, 127, 128, 34, 225, 29, 181, 0x7e, 0xaa, 0, 0x5a, 0xa0, 0x55, 233, 42, 112, 16,
        30, 180, 0x7e, 0xaa, 0, 0x5a, 0xa0, 0x55, 127, 127, 120, 141, 255, 0, 0x7e, 0xaa, 255,
        0x5a, 0xa0, 0x55, 241, 15, 240, 16, 14, 48, 0x7e, 0xaa, 0, 0x5a,
    ]);
    // SAFETY: The four complete aligned C records have initialized scalar fields
    // and an initialized trailing sentinel in each slot.
    unsafe { pad::pad_clamp(data.0.as_mut_ptr().cast()) };
    data.0
        == [
            0xa0, 0x55, 0x27, 0xd8, 0x13, 0xf0, 0, 0x96, 0x7e, 0xaa, 0, 0x5a, 0xa0, 0x55, 0xf8,
            0x1b, 0x3a, 0, 0, 0x96, 0x7e, 0xaa, 0, 0x5a, 0xa0, 0x55, 127, 127, 120, 141, 255, 0,
            0x7e, 0xaa, 255, 0x5a, 0xa0, 0x55, 0, 0, 255, 1, 0, 0x12, 0x7e, 0xaa, 0, 0x5a,
        ]
}

#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    ogc_system::init();
    let mut axes = START;
    let mut triggers = START;
    for x in 0_u8..=255 {
        for y in 0_u8..=255 {
            axes = fold(axes, [x, y, x, y, x.wrapping_add(y), x.wrapping_sub(y)], 0);
            triggers = fold(triggers, [0x80, 0x7f, 0xd0, 0xb1, x, y], 0);
        }
    }
    let mut errors = START;
    for e in [1, 127, -1, -2, -3] {
        errors = fold(errors, [0x80, 0x7f, 0xd0, 0xb1, 255, 0], e);
    }
    let axes_ok = axes == 0x9f9f_2150_9082_8c51;
    let triggers_ok = triggers == 0xf777_2200_f247_37a9;
    let errors_ok = errors == 0xa6de_dcf7_b558_8443;
    let slots_ok = matches_c_for_multiple_healthy_channels();
    ogc_system::report(format_args!(
        "PAD_CLAMP_RESULT axes={axes_ok} triggers={triggers_ok} errored={errors_ok} multi_and_tail={slots_ok}\n"
    ));
    i32::from(!(axes_ok && triggers_ok && errors_ok && slots_ok))
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("PAD_CLAMP_PANIC {info}\n"));
    loop {
        core::hint::spin_loop()
    }
}
