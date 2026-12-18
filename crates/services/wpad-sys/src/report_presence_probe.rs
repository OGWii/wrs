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
    let mut a = prev;
    let without_acceleration =
        shape_wiimote_input_report(&prev, &mut a, &calibration, &ir_expansion)
            && a.data_present == WPAD_DATA_BUTTONS | WPAD_DATA_EXPANSION
            && check_controls(&a)
            && a.ir.dot[0].rx == 333
            && a.ir.x == 901.0
            && a.orient.roll == 12.0
            && a.accel.x == 777;
    let mut b = prev;
    let with_acceleration =
        shape_wiimote_input_report(&prev, &mut b, &calibration, &accel_ir_expansion)
            && b.data_present
                == WPAD_DATA_BUTTONS | WPAD_DATA_ACCEL | WPAD_DATA_IR | WPAD_DATA_EXPANSION
            && check_controls(&b)
            && b.ir.dot[0].rx != 333
            && b.accel.x == 88;

    let short_rejected =
        !shape_wiimote_input_report(&prev, &mut a, &calibration, &ir_expansion[..18]);
    [without_acceleration, with_acceleration, short_rejected]
}
