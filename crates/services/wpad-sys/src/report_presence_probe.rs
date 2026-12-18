//! Inert packet fixtures for the PowerPC/Dolphin WPAD projection checks.
use crate::{
    Accel, Vec3w, WPAD_DATA_ACCEL, WPAD_DATA_BUTTONS, WPAD_DATA_EXPANSION, WPAD_DATA_IR,
    WPAD_EXP_NUNCHUK, WPAD_NUNCHUK_BUTTON_C, WpadData, wii_remote::shape_wiimote_input_report,
};

/// Exercises public event fields for ordinary 0x36/0x37 packets without a device.
pub fn dolphin_report_presence_probe() -> [bool; 3] {
    let mut prev = WpadData::default();
    prev.ir.vres = [640, 480];
    prev.ir.dot[0].rx = 333;
    prev.ir.x = 901.0;
    prev.orient.roll = 12.0;
    prev.accel.x = 777;
    prev.exp.type_ = WPAD_EXP_NUNCHUK as i32;

    let calibration = Accel {
        cal_g: Vec3w {
            x: 1023,
            y: 1023,
            z: 1023,
        },
        ..Accel::default()
    };
    let ir = [0x10, 0x20, 0x00, 0x30, 0x40, 0x50, 0x60, 0x00, 0x70, 0x80];
    let extension = [128, 130, 40, 50, 60, 0xfd];
    let mut ir_expansion = [0; 22];
    ir_expansion[..3].copy_from_slice(&[0x36, 0, 8]);
    ir_expansion[3..13].copy_from_slice(&ir);
    ir_expansion[13..19].copy_from_slice(&extension);
    let mut accel_ir_expansion = [0; 22];
    accel_ir_expansion[..6].copy_from_slice(&[0x37, 0, 8, 22, 33, 44]);
    accel_ir_expansion[6..16].copy_from_slice(&ir);
    accel_ir_expansion[16..].copy_from_slice(&extension);

    let check_controls = |data: &WpadData| {
        data.btns_h == (8 | WPAD_NUNCHUK_BUTTON_C)
            && data.exp.type_ == WPAD_EXP_NUNCHUK as i32
            && unsafe { data.exp.u.nunchuk.js.pos.x == 128 && data.exp.u.nunchuk.js.pos.y == 130 }
    };
    let mut history = crate::raw_ir_history::RawIrDotSizes::NEW;
    let mut a = prev;
    let without_acceleration =
        shape_wiimote_input_report(&prev, &mut a, &calibration, &ir_expansion, &mut history)
            && a.data_present == WPAD_DATA_BUTTONS | WPAD_DATA_EXPANSION
            && check_controls(&a)
            && a.ir.dot[0].rx == 333
            && a.ir.x == 901.0
            && a.orient.roll == 12.0
            && a.accel.x == 777;
    let mut b = prev;
    let with_acceleration = shape_wiimote_input_report(
        &prev,
        &mut b,
        &calibration,
        &accel_ir_expansion,
        &mut history,
    ) && b.data_present
        == WPAD_DATA_BUTTONS | WPAD_DATA_ACCEL | WPAD_DATA_IR | WPAD_DATA_EXPANSION
        && check_controls(&b)
        && b.ir.dot[0].rx != 333
        && b.accel.x == 88;

    let short_rejected = !shape_wiimote_input_report(
        &prev,
        &mut a,
        &calibration,
        &ir_expansion[..18],
        &mut history,
    );
    [without_acceleration, with_acceleration, short_rejected]
}

/// Uses valid ordinary report bytes to exercise raw size history independently
/// from public event flags; no adapter, controller link or storage is needed.
pub fn dolphin_raw_ir_history_probe() -> [bool; 9] {
    use crate::raw_ir_history::RawIrHistory;
    let mut initial = WpadData::default();
    initial.ir.vres = [640, 480];
    initial.exp.type_ = WPAD_EXP_NUNCHUK as i32;
    initial.exp.u.nunchuk = crate::Nunchuk {
        js: crate::Joystick {
            min: crate::Vec2b { x: 16, y: 16 },
            center: crate::Vec2b { x: 128, y: 128 },
            max: crate::Vec2b { x: 240, y: 240 },
            ..crate::Joystick::default()
        },
        ..crate::Nunchuk::default()
    };
    let extension = [128, 128, 0, 0, 100, 0xff];
    let calibration = Accel {
        cal_g: Vec3w {
            x: 400,
            y: 400,
            z: 400,
        },
        ..Accel::default()
    };
    // Two angled visible dots and two hidden dots in basic mode. Raw X is mirrored,
    // and an encoded Y of 1023 means invisible.
    let points = [(400u16, 340u16), (387, 325), (588, 362), (1, 1023)];
    let mut extended = [0; 22];
    extended[..6].copy_from_slice(&[0x33, 0, 8, 0, 0, 100]);
    for (idx, &(rx, y)) in points.iter().enumerate() {
        let x = 1023 - rx;
        let base = 6 + idx * 3;
        extended[base..base + 3].copy_from_slice(&[
            x as u8,
            y as u8,
            ((x >> 8) as u8) << 4 | ((y >> 8) as u8) << 6 | (5 + idx as u8),
        ]);
    }
    let basic = |hide_first: bool| {
        let mut out = [0; 10];
        for (idx, &(rx, supplied_y)) in points.iter().enumerate() {
            let x = 1023 - rx;
            let y = if idx == 0 && hide_first {
                1023
            } else {
                supplied_y
            };
            let base = (idx / 2) * 5;
            if idx & 1 == 0 {
                out[base] = x as u8;
                out[base + 1] = y as u8;
                out[base + 2] |= ((x >> 8) as u8) << 4 | ((y >> 8) as u8) << 6;
            } else {
                out[base + 3] = x as u8;
                out[base + 4] = y as u8;
                out[base + 2] |= (x >> 8) as u8 | ((y >> 8) as u8) << 2;
            }
        }
        out
    };
    let mut without_accel = [0; 22];
    without_accel[..3].copy_from_slice(&[0x36, 0, 8]);
    without_accel[3..13].copy_from_slice(&basic(false));
    without_accel[13..19].copy_from_slice(&extension);
    let mut with_accel = [0; 22];
    with_accel[..6].copy_from_slice(&[0x37, 0, 8, 0, 0, 100]);
    with_accel[6..16].copy_from_slice(&basic(true));
    with_accel[16..22].copy_from_slice(&extension);

    let mut history = RawIrHistory::<2>::NEW;
    history.start_service();
    let mut raw = history.snapshot(0);
    let mut ext = initial;
    let seeded =
        shape_wiimote_input_report(&initial, &mut ext, &calibration, &extended, &mut raw.sizes)
            && history.commit(raw)
            && ext.ir.dot[0].size == 5
            && ext.ir.dot[0].visible == 1;

    // A fresh public destination after link disconnect/attach does not
    // reset the native WPAD channel's Wiiuse allocation.
    let mut retained_sizes = history.snapshot(0).sizes;
    let mut retained = initial;
    let saw_retained = shape_wiimote_input_report(
        &initial,
        &mut retained,
        &calibration,
        &with_accel,
        &mut retained_sizes,
    );
    let retains_hidden = seeded
        && saw_retained
        && retained.ir.dot[0].visible == 0
        && retained.ir.dot[0].size == 5
        && retained.ir.dot[1].visible == 1
        && retained.ir.dot[1].size == 0
        && retained.ir.dot[3].visible == 0
        && retained.ir.dot[3].size == 8;

    let mut suppress_sizes = history.snapshot(0).sizes;
    let mut suppressed = ext;
    let internal_only = shape_wiimote_input_report(
        &ext,
        &mut suppressed,
        &calibration,
        &without_accel,
        &mut suppress_sizes,
    ) && suppressed.data_present == WPAD_DATA_BUTTONS | WPAD_DATA_EXPANSION
        && suppressed.ir.dot[0].size == 5
        && suppressed.ir.dot[0].visible == 1;
    let mut later = initial;
    let saw_later = shape_wiimote_input_report(
        &initial,
        &mut later,
        &calibration,
        &with_accel,
        &mut suppress_sizes,
    );
    let internal_clears = internal_only
        && saw_later
        && later.ir.dot[0].visible == 0
        && later.ir.dot[0].size == 0
        && later.ir.dot[3].size == 8;

    let expected_angle = -libm::atan2f(37.0, 201.0).to_degrees();
    let angle = saw_retained
        && saw_later
        && retained.ir.raw_valid != 0
        && retained.ir.num_dots == 2
        && retained.ir.angle.to_bits() == later.ir.angle.to_bits()
        && retained.orient.yaw.is_finite()
        && retained.orient.yaw.to_bits() == later.orient.yaw.to_bits()
        && (retained.ir.angle - expected_angle).abs() < 0.05;

    let mut invalid_sizes = history.snapshot(0).sizes;
    let mut invalid = ext;
    let short = !shape_wiimote_input_report(
        &ext,
        &mut invalid,
        &calibration,
        &without_accel[..18],
        &mut invalid_sizes,
    ) && !shape_wiimote_input_report(
        &ext,
        &mut invalid,
        &calibration,
        &with_accel[..21],
        &mut invalid_sizes,
    ) && !shape_wiimote_input_report(
        &ext,
        &mut invalid,
        &calibration,
        &extended[..17],
        &mut invalid_sizes,
    ) && invalid_sizes == history.snapshot(0).sizes;

    let other_clean = history.snapshot(1).sizes == crate::raw_ir_history::RawIrDotSizes::NEW;
    history.start_service();
    let mut fresh_sizes = history.snapshot(0).sizes;
    let mut fresh = initial;
    let restart = other_clean
        && !history.commit(raw)
        && shape_wiimote_input_report(
            &initial,
            &mut fresh,
            &calibration,
            &with_accel,
            &mut fresh_sizes,
        )
        && fresh.ir.dot[0].visible == 0
        && fresh.ir.dot[0].size == 0
        && fresh.ir.dot[3].size == 0;
    let [native, repeat_init, ownership, fresh_init] =
        crate::powerpc_backend::dolphin_native_raw_ir_history_probe(
            &extended,
            &without_accel,
            &with_accel,
        );
    [
        retains_hidden,
        internal_clears,
        angle,
        short,
        restart,
        native,
        repeat_init,
        ownership,
        fresh_init,
    ]
}
