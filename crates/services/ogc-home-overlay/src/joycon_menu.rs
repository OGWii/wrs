//! Menu-only defaults for a single Joy-Con held sideways, rail up and stick left.
use ogc_controller::{Axes, Buttons, ControllerKind};

use crate::Key;

/// Shared profile for the two sideways Joy-Con grips. Buttons are named in
/// their printed, upright orientation. This never changes gameplay reports.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JoyConMenuProfile {
    Left,
    Right,
}

impl JoyConMenuProfile {
    pub const fn for_kind(kind: ControllerKind) -> Option<Self> {
        match kind {
            ControllerKind::JoyConLeft => Some(Self::Left),
            ControllerKind::JoyConRight => Some(Self::Right),
            _ => None,
        }
    }

    /// (Menu right, menu up), in the same units as the normalized stick.
    pub const fn stick(self, axes: Axes) -> (i16, i16) {
        match self {
            Self::Left => (axes.left_y.saturating_neg(), axes.left_x),
            Self::Right => (axes.right_y, axes.right_x.saturating_neg()),
        }
    }

    /// Right face button confirms, bottom face button goes back. The rail
    /// buttons never produce menu keys, even when pressed separately.
    pub fn keys(self, buttons: Buttons) -> impl Iterator<Item = Key> + Clone {
        let (confirm, back, home) = match self {
            Self::Left => (Buttons::DOWN, Buttons::LEFT, Buttons::CAPTURE),
            Self::Right => (Buttons::X, Buttons::A, Buttons::HOME),
        };
        [
            (home, Key::Home),
            (confirm, Key::Confirm),
            (back, Key::Back),
        ]
        .into_iter()
        .filter_map(move |(button, key)| buttons.contains(button).then_some(key))
    }

    /// The current half's L or R action. ZL aliases L and ZR aliases R.
    /// Rail SL/SR stay separate for Change Order.
    pub const fn shoulders(self, buttons: Buttons) -> (bool, bool) {
        match self {
            Self::Left => (
                buttons.contains(Buttons::L) || buttons.contains(Buttons::ZL),
                false,
            ),
            Self::Right => (
                false,
                buttons.contains(Buttons::R) || buttons.contains(Buttons::ZR),
            ),
        }
    }

    pub const fn back_hold_label(self) -> &'static str {
        match self {
            Self::Left => "Back (Hold Left)",
            Self::Right => "Back (Hold A)",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoded_joycon_reports_keep_rail_chord_out_of_menu_actions() {
        use ogc_controller::{
            SwitchAxisCalibration, SwitchCalibration, SwitchCalibrationSource,
            SwitchStickCalibration, map_switch_hid_report_calibrated,
        };
        let axis = SwitchAxisCalibration {
            min: 0,
            center: 2048,
            max: 4095,
        };
        let stick = SwitchStickCalibration {
            x: axis,
            y: axis,
            source: SwitchCalibrationSource::Factory,
        };
        let calibration = SwitchCalibration {
            left: Some(stick),
            right: Some(stick),
        };
        for (kind, offset, confirm, back, home) in [
            (ControllerKind::JoyConLeft, 5, 0x01, 0x08, 0x20),
            (ControllerKind::JoyConRight, 3, 0x02, 0x08, 0x10),
        ] {
            let profile = JoyConMenuProfile::for_kind(kind).unwrap();
            let report = |face, shared| {
                let mut report = [0; 12];
                report[0] = 0x30;
                report[offset] = face;
                report[4] = shared;
                map_switch_hid_report_calibrated(kind, &report, calibration)
                    .unwrap()
                    .buttons
            };
            assert_eq!(profile.keys(report(confirm, 0)).next(), Some(Key::Confirm));
            assert_eq!(profile.keys(report(back, 0)).next(), Some(Key::Back));
            assert_eq!(profile.keys(report(0, home)).next(), Some(Key::Home));
            assert_eq!(
                profile.keys(report(0, 0x01)).next(),
                None,
                "Minus is not HOME"
            );
            let expected = (
                profile == JoyConMenuProfile::Left,
                profile == JoyConMenuProfile::Right,
            );
            assert_eq!(profile.shoulders(report(0x40, 0)), expected);
            assert_eq!(profile.shoulders(report(0x80, 0)), expected);
            for rail in [0x10, 0x20, 0x30] {
                let buttons = report(rail, 0);
                assert_ne!(buttons.bits(), 0);
                assert_eq!(profile.keys(buttons).next(), None);
                assert_eq!(profile.shoulders(buttons), (false, false));
                use crate::controller_dashboard::PlayerOrderAction;
                assert_eq!(
                    PlayerOrderAction::from_keys(profile.keys(buttons), false),
                    PlayerOrderAction::Stay,
                );
            }
        }
        assert_eq!(
            JoyConMenuProfile::for_kind(ControllerKind::JoyConPair),
            None
        );
        assert_eq!(JoyConMenuProfile::for_kind(ControllerKind::SwitchPro), None);
    }
}
