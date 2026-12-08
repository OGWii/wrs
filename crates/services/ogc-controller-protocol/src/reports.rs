//! Map device reports to shared button and axis types.
use crate::{Axes, Buttons, ControllerKind, switch::parse_switch_standard_report, xbox_report};

/// Result of parsing a controller HID input report.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct MappedControllerReport {
    pub kind: ControllerKind,
    pub buttons: Buttons,
    pub axes: Axes,
}

/// Errors from calibrated Switch report mapping.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SwitchReportError {
    UnsupportedKind,
    MalformedReport,
    MissingLeftCalibration,
    MissingRightCalibration,
    InvalidCalibration,
}

/// Decode a known Bluetooth controller format without calibration.
///
/// Switch reports require [`map_switch_hid_report_calibrated`] and return
/// `None` here. Unknown families require a descriptor or explicit device
/// driver; this function does not guess one.
pub fn map_bluetooth_hid_report(
    kind: ControllerKind,
    report: &[u8],
) -> Option<MappedControllerReport> {
    match kind {
        ControllerKind::XboxOne => map_xbox_hid_report(report),
        _ => None,
    }
}

/// HORI Pokken Tournament pad (0f0d:0092): no report ID; buttons occupy
/// bytes 0/1, the hat byte 2, and four axis bytes 3..6.
/// Reference: https://github.com/FIX94/Nintendont/issues/240
pub fn map_pokken_hid_report(report: &[u8]) -> Option<MappedControllerReport> {
    if report.len() < 8 {
        return None;
    }
    let mut buttons = Buttons::empty();
    for (mask, button) in [
        (0x01, Buttons::Y),
        (0x02, Buttons::B),
        (0x04, Buttons::A),
        (0x08, Buttons::X),
        (0x10, Buttons::L),
        (0x20, Buttons::R),
        (0x40, Buttons::ZL),
        (0x80, Buttons::ZR),
    ] {
        map_if_u8(&mut buttons, report[0], mask, button);
    }
    map_if_u8(&mut buttons, report[1], 0x01, Buttons::SELECT);
    map_if_u8(&mut buttons, report[1], 0x02, Buttons::START);
    map_if_u8(&mut buttons, report[1], 0x04, Buttons::L_STICK);
    map_if_u8(&mut buttons, report[1], 0x08, Buttons::R_STICK);
    map_if_u8(&mut buttons, report[1], 0x10, Buttons::HOME);
    map_hat(&mut buttons, report[2] & 0x0f);
    Some(MappedControllerReport {
        kind: ControllerKind::GenericUsbHid,
        buttons,
        axes: Axes {
            left_x: normalize_u8_axis(report[3]),
            left_y: invert_axis(normalize_u8_axis(report[4])),
            right_x: normalize_u8_axis(report[5]),
            right_y: invert_axis(normalize_u8_axis(report[6])),
            ..Axes::default()
        },
    })
}

fn map_xbox_hid_report(report: &[u8]) -> Option<MappedControllerReport> {
    let xbox_report::XboxInput::State {
        buttons: raw,
        hat,
        sticks,
        triggers,
    } = xbox_report::decode(report)?
    else {
        return None;
    };
    let mut buttons = Buttons::empty();
    for (bit, button) in [
        Buttons::A,
        Buttons::B,
        Buttons::X,
        Buttons::Y,
        Buttons::L,
        Buttons::R,
        Buttons::SELECT,
        Buttons::START,
        Buttons::L_STICK,
        Buttons::R_STICK,
        Buttons::HOME,
    ]
    .into_iter()
    .enumerate()
    {
        if raw & (1 << bit) != 0 {
            buttons.insert(button);
        }
    }
    if (1..=8).contains(&hat) {
        map_hat(&mut buttons, hat - 1);
    }
    if triggers[0] > 127 {
        buttons.insert(Buttons::ZL);
    }
    if triggers[1] > 127 {
        buttons.insert(Buttons::ZR);
    }
    Some(MappedControllerReport {
        kind: ControllerKind::XboxOne,
        buttons,
        axes: Axes {
            left_x: sticks[0],
            left_y: sticks[1],
            right_x: sticks[2],
            right_y: sticks[3],
            left_trigger: triggers[0],
            right_trigger: triggers[1],
        }
        .clamp_normalized(),
    })
}

/// Map a Switch-family report with validated stick calibration from the host.
/// Single Joy-Con reports use only that Joy-Con's stick and physical controls.
pub fn map_switch_hid_report_calibrated(
    kind: ControllerKind,
    report: &[u8],
    calibration: crate::switch::SwitchCalibration,
) -> Result<MappedControllerReport, SwitchReportError> {
    let (needs_left, needs_right) = match kind {
        ControllerKind::SwitchPro => (true, true),
        ControllerKind::JoyConLeft => (true, false),
        ControllerKind::JoyConRight => (false, true),
        _ => return Err(SwitchReportError::UnsupportedKind),
    };
    let parsed = parse_switch_standard_report(report).ok_or(SwitchReportError::MalformedReport)?;
    let mut axes = Axes::default();
    if needs_left {
        let stick = calibration
            .left
            .ok_or(SwitchReportError::MissingLeftCalibration)?;
        axes.left_x = stick
            .x
            .normalize(parsed.left_stick_x)
            .ok_or(SwitchReportError::InvalidCalibration)?;
        axes.left_y = stick
            .y
            .normalize(parsed.left_stick_y)
            .ok_or(SwitchReportError::InvalidCalibration)?;
    }
    if needs_right {
        let stick = calibration
            .right
            .ok_or(SwitchReportError::MissingRightCalibration)?;
        axes.right_x = stick
            .x
            .normalize(parsed.right_stick_x)
            .ok_or(SwitchReportError::InvalidCalibration)?;
        axes.right_y = stick
            .y
            .normalize(parsed.right_stick_y)
            .ok_or(SwitchReportError::InvalidCalibration)?;
    }
    Ok(map_switch_standard_report(kind, parsed, axes, true))
}

fn map_switch_standard_report(
    kind: ControllerKind,
    parsed: crate::switch::SwitchStandardReport,
    mut axes: Axes,
    filter_single_joycon_controls: bool,
) -> MappedControllerReport {
    let mut right = parsed.right_buttons;
    let mut shared = parsed.shared_buttons;
    let mut left = parsed.left_buttons;
    if filter_single_joycon_controls {
        match kind {
            ControllerKind::JoyConLeft => {
                right = 0;
                shared &= !0x16; // Ignore Plus, right-stick, and Home on a left Joy-Con.
            }
            ControllerKind::JoyConRight => {
                left = 0;
                shared &= !0x29; // Ignore Minus, left-stick, and Capture on a right Joy-Con.
            }
            _ => {}
        }
    }
    let mut buttons = Buttons::empty();

    map_if_u8(&mut buttons, right, 0x01, Buttons::Y);
    map_if_u8(&mut buttons, right, 0x02, Buttons::X);
    map_if_u8(&mut buttons, right, 0x04, Buttons::B);
    map_if_u8(&mut buttons, right, 0x08, Buttons::A);
    map_if_u8(&mut buttons, right, 0x10, Buttons::SR);
    map_if_u8(&mut buttons, right, 0x20, Buttons::SL);
    map_if_u8(&mut buttons, right, 0x40, Buttons::R);
    map_if_u8(&mut buttons, right, 0x80, Buttons::ZR);

    map_if_u8(&mut buttons, shared, 0x01, Buttons::SELECT);
    map_if_u8(&mut buttons, shared, 0x02, Buttons::START);
    map_if_u8(&mut buttons, shared, 0x04, Buttons::R_STICK);
    map_if_u8(&mut buttons, shared, 0x08, Buttons::L_STICK);
    map_if_u8(&mut buttons, shared, 0x10, Buttons::HOME);
    map_if_u8(&mut buttons, shared, 0x20, Buttons::CAPTURE);

    map_if_u8(&mut buttons, left, 0x01, Buttons::DOWN);
    map_if_u8(&mut buttons, left, 0x02, Buttons::UP);
    map_if_u8(&mut buttons, left, 0x04, Buttons::RIGHT);
    map_if_u8(&mut buttons, left, 0x08, Buttons::LEFT);
    map_if_u8(&mut buttons, left, 0x10, Buttons::SR);
    map_if_u8(&mut buttons, left, 0x20, Buttons::SL);
    map_if_u8(&mut buttons, left, 0x40, Buttons::L);
    map_if_u8(&mut buttons, left, 0x80, Buttons::ZL);

    axes.left_trigger = if buttons.contains(Buttons::ZL) {
        255
    } else {
        0
    };
    axes.right_trigger = if buttons.contains(Buttons::ZR) {
        255
    } else {
        0
    };
    MappedControllerReport {
        kind,
        buttons,
        axes,
    }
}

pub fn map_hat(buttons: &mut Buttons, hat: u8) {
    match hat {
        0 => buttons.insert(Buttons::UP),
        1 => {
            buttons.insert(Buttons::UP);
            buttons.insert(Buttons::RIGHT);
        }
        2 => buttons.insert(Buttons::RIGHT),
        3 => {
            buttons.insert(Buttons::DOWN);
            buttons.insert(Buttons::RIGHT);
        }
        4 => buttons.insert(Buttons::DOWN),
        5 => {
            buttons.insert(Buttons::DOWN);
            buttons.insert(Buttons::LEFT);
        }
        6 => buttons.insert(Buttons::LEFT),
        7 => {
            buttons.insert(Buttons::UP);
            buttons.insert(Buttons::LEFT);
        }
        _ => {}
    }
}

pub fn normalize_i8(value: i8) -> i16 {
    (value as i16 * 256).clamp(-32767, 32767)
}

fn normalize_u8_axis(value: u8) -> i16 {
    ((value as i16 - 128) * 256).clamp(-32767, 32767)
}

/// Normalize one byte axis against its reported asymmetric calibration range.
pub fn normalize_calibrated_axis(value: u8, min: u8, center: u8, max: u8) -> i16 {
    let value = i32::from(value);
    let center = i32::from(center);
    let delta = value - center;
    let range = if delta < 0 {
        center - i32::from(min)
    } else {
        i32::from(max) - center
    };
    if range <= 0 {
        return 0;
    }
    (delta * 32767 / range).clamp(-32767, 32767) as i16
}

pub fn invert_axis(value: i16) -> i16 {
    if value == i16::MIN { i16::MAX } else { -value }
}

pub fn map_if_u8(buttons: &mut Buttons, raw: u8, mask: u8, button: Buttons) {
    if raw & mask != 0 {
        buttons.insert(button);
    }
}

pub fn map_if_u16(buttons: &mut Buttons, raw: u16, mask: u16, button: Buttons) {
    if raw & mask != 0 {
        buttons.insert(button);
    }
}

pub fn map_if_u32(buttons: &mut Buttons, raw: u32, mask: u32, button: Buttons) {
    if raw & mask != 0 {
        buttons.insert(button);
    }
}
