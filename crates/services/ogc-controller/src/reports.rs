use crate::ControllerKind;
use ogc_bt_sync as bt;

pub(crate) use ogc_controller_protocol::reports::map_hat;
#[cfg(any(test, target_arch = "powerpc"))]
pub(crate) use ogc_controller_protocol::reports::normalize_calibrated_axis;
pub use ogc_controller_protocol::reports::{
    MappedControllerReport, SwitchReportError, map_bluetooth_hid_report, map_pokken_hid_report,
    map_switch_hid_report_calibrated,
};
#[cfg(target_arch = "powerpc")]
pub(crate) use ogc_controller_protocol::reports::{map_if_u16, map_if_u32, normalize_i8};

/// Stable text for visible startup and structured probe logs.
pub fn bluetooth_stage_text(stage: bt::HostStage) -> &'static str {
    match stage {
        bt::HostStage::Disabled => "BLUETOOTH DISABLED",
        bt::HostStage::AdapterOpen => "BLUETOOTH ADAPTER OPEN",
        bt::HostStage::Reset => "BLUETOOTH HCI RESET",
        bt::HostStage::BufferSize => "BLUETOOTH BUFFER SIZE",
        bt::HostStage::Configure => "BLUETOOTH ADAPTER CONFIGURATION",
        bt::HostStage::Features => "BLUETOOTH ADAPTER FEATURES",
        bt::HostStage::Pairing => "BLUETOOTH PAIRING SETUP",
        bt::HostStage::StoredKeys => "BLUETOOTH STORED KEYS",
        bt::HostStage::AdapterPatch => "BLUETOOTH ADAPTER PATCH",
        bt::HostStage::Address => "BLUETOOTH ADAPTER ADDRESS",
        bt::HostStage::ScanEnable => "BLUETOOTH SCAN ENABLE",
        bt::HostStage::EventFilter => "BLUETOOTH EVENT FILTER",
        bt::HostStage::Ready => "BLUETOOTH READY",
        bt::HostStage::Failed => "BLUETOOTH FAILED",
        bt::HostStage::Closing => "BLUETOOTH CLOSING",
    }
}

/// Detects a Bluetooth controller family from its advertised name and class.
pub fn detect_bluetooth_controller_kind(name: &[u8], class: bt::ClassOfDevice) -> ControllerKind {
    match bt::ControllerFamily::from_name(name) {
        bt::ControllerFamily::JoyConLeft => ControllerKind::JoyConLeft,
        bt::ControllerFamily::JoyConRight => ControllerKind::JoyConRight,
        bt::ControllerFamily::SwitchPro => ControllerKind::SwitchPro,
        bt::ControllerFamily::Xbox => ControllerKind::XboxOne,
        _ if class.likely_game_controller() => ControllerKind::GenericBluetoothHid,
        _ => ControllerKind::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Buttons;
    use bt::switch::*;

    #[test]
    fn bluetooth_stage_text_identifies_each_lifecycle_stage() {
        for (stage, expected) in [
            (bt::HostStage::Disabled, "BLUETOOTH DISABLED"),
            (bt::HostStage::AdapterOpen, "BLUETOOTH ADAPTER OPEN"),
            (bt::HostStage::Reset, "BLUETOOTH HCI RESET"),
            (bt::HostStage::BufferSize, "BLUETOOTH BUFFER SIZE"),
            (bt::HostStage::Configure, "BLUETOOTH ADAPTER CONFIGURATION"),
            (bt::HostStage::Features, "BLUETOOTH ADAPTER FEATURES"),
            (bt::HostStage::Pairing, "BLUETOOTH PAIRING SETUP"),
            (bt::HostStage::StoredKeys, "BLUETOOTH STORED KEYS"),
            (bt::HostStage::AdapterPatch, "BLUETOOTH ADAPTER PATCH"),
            (bt::HostStage::Address, "BLUETOOTH ADAPTER ADDRESS"),
            (bt::HostStage::ScanEnable, "BLUETOOTH SCAN ENABLE"),
            (bt::HostStage::EventFilter, "BLUETOOTH EVENT FILTER"),
            (bt::HostStage::Ready, "BLUETOOTH READY"),
            (bt::HostStage::Failed, "BLUETOOTH FAILED"),
            (bt::HostStage::Closing, "BLUETOOTH CLOSING"),
        ] {
            assert_eq!(bluetooth_stage_text(stage), expected);
        }
    }

    #[test]
    fn calibrated_axes_use_symmetric_endpoints_from_fixed_samples() {
        assert_eq!(normalize_calibrated_axis(30, 30, 131, 222), -32767);
        assert_eq!(normalize_calibrated_axis(131, 30, 131, 222), 0);
        assert_eq!(normalize_calibrated_axis(222, 30, 131, 222), 32767);
        assert_eq!(normalize_calibrated_axis(0, 126, 126, 126), 0);
    }

    #[test]
    fn pokken_face_buttons_and_hat_use_fixed_offsets() {
        let neutral = [0, 0, 15, 128, 128, 128, 128, 0];
        assert!(map_pokken_hid_report(&neutral).unwrap().buttons.is_empty());
        for (raw, expected) in [
            (1, Buttons::Y),
            (2, Buttons::B),
            (4, Buttons::A),
            (8, Buttons::X),
        ] {
            let mut report = neutral;
            report[0] = raw;
            assert_eq!(map_pokken_hid_report(&report).unwrap().buttons, expected);
        }
        let mut report = neutral;
        report[1] = 2;
        report[2] = 2;
        assert_eq!(
            map_pokken_hid_report(&report).unwrap().buttons,
            Buttons::START | Buttons::RIGHT
        );
        assert!(map_pokken_hid_report(&neutral[..7]).is_none());
    }

    #[test]
    fn uncalibrated_bluetooth_switch_reports_are_rejected() {
        let report = [
            0x30, 0, 0, 0x08, 0x02, 0x02, 0x00, 0x08, 0x80, 0x00, 0x08, 0x80,
        ];
        for kind in [
            ControllerKind::JoyConLeft,
            ControllerKind::JoyConRight,
            ControllerKind::SwitchPro,
        ] {
            assert_eq!(map_bluetooth_hid_report(kind, &report), None);
        }
    }

    #[test]
    fn parses_switch_standard_report_fields() {
        let report = [
            0x30, 0x44, 0x91, 0x08, 0x02, 0x80, 0x34, 0x12, 0xab, 0xcd, 0x3f, 0x12,
        ];
        let parsed = parse_switch_standard_report(&report).unwrap();

        assert_eq!(parsed.report_id, SWITCH_HID_INPUT_STANDARD);
        assert_eq!(parsed.timer, 0x44);
        assert_eq!(parsed.battery_connection, 0x91);
        assert_eq!(parsed.right_buttons, 0x08);
        assert_eq!(parsed.shared_buttons, 0x02);
        assert_eq!(parsed.left_buttons, 0x80);
        assert_eq!(parsed.left_stick_x, 0x234);
        assert_eq!(parsed.left_stick_y, 0xab1);
        assert_eq!(parsed.right_stick_x, 0xfcd);
        assert_eq!(parsed.right_stick_y, 0x123);
    }

    #[test]
    fn parses_switch_subcommand_ack() {
        let mut report = [0u8; 18];
        report[0] = SWITCH_HID_INPUT_SUBCOMMAND_ACK;
        report[13] = 0x80;
        report[14] = SWITCH_SUBCMD_SET_REPORT_MODE;
        report[15..18].copy_from_slice(&[1, 2, 3]);

        let ack = parse_switch_subcommand_ack(&report).unwrap();
        assert!(ack.ack);
        assert_eq!(ack.ack_type, 0);
        assert_eq!(ack.subcommand, SWITCH_SUBCMD_SET_REPORT_MODE);
        assert_eq!(ack.data, &[1, 2, 3]);
    }

    #[test]
    fn calibrated_switch_report_preserves_trigger_mapping() {
        let report = [
            0x30, 0, 0, 0x80, 0x00, 0x80, 0x00, 0x05, 0xa0, 0x00, 0x03, 0x90,
        ];
        let mapped = map_switch_hid_report_calibrated(
            ControllerKind::SwitchPro,
            &report,
            asymmetric_switch_calibration(),
        )
        .unwrap();
        assert!(mapped.buttons.contains(Buttons::ZR));
        assert!(mapped.buttons.contains(Buttons::ZL));
        assert_eq!(mapped.axes.left_trigger, 255);
        assert_eq!(mapped.axes.right_trigger, 255);
    }

    #[test]
    fn known_xbox_bluetooth_report_keeps_its_explicit_mapping() {
        let mut report = [0u8; 17];
        report[0] = 1;
        report[1..3].copy_from_slice(&u16::MAX.to_le_bytes());
        report[3..5].copy_from_slice(&0u16.to_le_bytes());
        report[9..11].copy_from_slice(&1023u16.to_le_bytes());
        report[13] = 8;
        report[14] = 1;
        let mapped = map_bluetooth_hid_report(ControllerKind::XboxOne, &report).unwrap();

        assert_eq!(mapped.kind, ControllerKind::XboxOne);
        assert!(mapped.buttons.contains(Buttons::A));
        assert!(mapped.buttons.contains(Buttons::UP));
        assert_eq!(mapped.axes.left_x, 32767);
        assert_eq!(mapped.axes.left_y, 32767);
        assert_eq!(mapped.axes.left_trigger, 255);
    }

    fn asymmetric_switch_calibration() -> bt::switch::SwitchCalibration {
        use bt::switch::{SwitchAxisCalibration as Axis, SwitchCalibration as Calibration};
        use bt::switch::{SwitchCalibrationSource as Source, SwitchStickCalibration as Stick};
        Calibration {
            left: Some(Stick {
                x: Axis {
                    min: 1000,
                    center: 1200,
                    max: 1800,
                },
                y: Axis {
                    min: 2000,
                    center: 2500,
                    max: 3000,
                },
                source: Source::User,
            }),
            right: Some(Stick {
                x: Axis {
                    min: 500,
                    center: 700,
                    max: 1000,
                },
                y: Axis {
                    min: 2000,
                    center: 2200,
                    max: 2600,
                },
                source: Source::Factory,
            }),
        }
    }

    #[test]
    fn calibrated_switch_report_uses_asymmetric_axes_and_fixed_raw_fixture() {
        // Stick bytes encode L=(0x500,0xa00), R=(0x300,0x900).
        let report = [0x30, 0, 0, 0, 0, 0, 0x00, 0x05, 0xa0, 0x00, 0x03, 0x90];
        let mapped = map_switch_hid_report_calibrated(
            ControllerKind::SwitchPro,
            &report,
            asymmetric_switch_calibration(),
        )
        .unwrap();
        assert_eq!(mapped.axes.left_x, 4368);
        assert_eq!(mapped.axes.left_y, 3932);
        assert_eq!(mapped.axes.right_x, 7427);
        assert_eq!(mapped.axes.right_y, 8519);
    }

    #[test]
    fn calibrated_switch_report_clamps_to_calibrated_endpoints() {
        // L=(0x000,0xfff), R=(0x000,0xfff), outside both configured ranges.
        let report = [0x30, 0, 0, 0, 0, 0, 0x00, 0xf0, 0xff, 0x00, 0xf0, 0xff];
        let mapped = map_switch_hid_report_calibrated(
            ControllerKind::SwitchPro,
            &report,
            asymmetric_switch_calibration(),
        )
        .unwrap();
        assert_eq!(mapped.axes.left_x, -32768);
        assert_eq!(mapped.axes.left_y, 32767);
        assert_eq!(mapped.axes.right_x, -32768);
        assert_eq!(mapped.axes.right_y, 32767);
    }

    #[test]
    fn calibrated_mapping_rejects_missing_or_invalid_required_calibration() {
        let report = [0x30, 0, 0, 0, 0, 0, 0x00, 0x05, 0xa0, 0x00, 0x03, 0x90];
        let mut calibration = asymmetric_switch_calibration();
        calibration.left = None;
        assert_eq!(
            map_switch_hid_report_calibrated(ControllerKind::SwitchPro, &report, calibration),
            Err(SwitchReportError::MissingLeftCalibration)
        );

        let mut calibration = asymmetric_switch_calibration();
        calibration.left.as_mut().unwrap().x.center = 1000;
        assert_eq!(
            map_switch_hid_report_calibrated(ControllerKind::SwitchPro, &report, calibration),
            Err(SwitchReportError::InvalidCalibration)
        );
    }

    #[test]
    fn calibrated_single_joycon_uses_only_its_axes_and_controls() {
        // Both sides report face buttons and shared controls. A left Joy-Con
        // has no right stick, face buttons, Plus, right stick button, or Home.
        let report = [
            0x30, 0, 0, 0x08, 0x1f, 0x02, 0x00, 0x05, 0xa0, 0x00, 0x03, 0x90,
        ];
        let mapped = map_switch_hid_report_calibrated(
            ControllerKind::JoyConLeft,
            &report,
            asymmetric_switch_calibration(),
        )
        .unwrap();
        assert!(mapped.buttons.contains(Buttons::UP));
        assert!(mapped.buttons.contains(Buttons::SELECT));
        assert!(!mapped.buttons.contains(Buttons::A));
        assert!(!mapped.buttons.contains(Buttons::START));
        assert!(!mapped.buttons.contains(Buttons::R_STICK));
        assert!(!mapped.buttons.contains(Buttons::HOME));
        assert_eq!(mapped.axes.left_x, 4368);
        assert_eq!(mapped.axes.right_x, 0);
        assert_eq!(mapped.axes.right_y, 0);

        let mut calibration = asymmetric_switch_calibration();
        calibration.right = None;
        assert!(
            map_switch_hid_report_calibrated(ControllerKind::JoyConLeft, &report, calibration,)
                .is_ok()
        );
    }

    #[test]
    fn rejects_malformed_reports() {
        assert_eq!(
            map_bluetooth_hid_report(ControllerKind::JoyConLeft, &[0x30, 0]),
            None
        );
    }

    #[test]
    fn matching_shoulders_or_triggers_join_but_mixed_reports_do_not() {
        let sample = |kind, left, right| {
            let report = [
                0x30, 0, 0, right, 0, left, 0x00, 0x05, 0xa0, 0x00, 0x03, 0x90,
            ];
            let decoded =
                map_switch_hid_report_calibrated(kind, &report, asymmetric_switch_calibration())
                    .unwrap();
            crate::ControllerState {
                connected: true,
                kind,
                buttons: decoded.buttons,
                axes: decoded.axes,
                ..crate::ControllerState::empty()
            }
        };
        let left = ControllerKind::JoyConLeft;
        let right = ControllerKind::JoyConRight;
        assert_eq!(
            crate::joycon::join_chord(
                [(2, sample(left, 0x40, 0)), (3, sample(right, 0, 0x40)),].into_iter()
            ),
            Some((2, 3))
        );
        assert_eq!(
            crate::joycon::join_chord(
                [(2, sample(left, 0x80, 0)), (3, sample(right, 0, 0x40)),].into_iter()
            ),
            None
        );
    }

    #[test]
    fn detects_switch_controller_names() {
        let class = bt::ClassOfDevice::new([0x08, bt::CLASS_MAJOR_PERIPHERAL, 0x00]);
        assert_eq!(
            detect_bluetooth_controller_kind(b"Nintendo Joy-Con (L)", class),
            ControllerKind::JoyConLeft
        );
        assert_eq!(
            detect_bluetooth_controller_kind(b"Pro Controller", class),
            ControllerKind::SwitchPro
        );
        assert_eq!(
            detect_bluetooth_controller_kind(b"8BitDo Pad", class),
            ControllerKind::GenericBluetoothHid
        );
    }

    #[test]
    fn third_party_names_do_not_select_nintendo_protocols() {
        let class = bt::ClassOfDevice::new([0x08, bt::CLASS_MAJOR_PERIPHERAL, 0x00]);
        for name in [
            b"PDP Pro Controller".as_slice(),
            b"Third Party Joy-Con (L)".as_slice(),
            b"Joy-Con (R) clone".as_slice(),
            b"Xbox compatible gamepad".as_slice(),
        ] {
            assert_eq!(
                detect_bluetooth_controller_kind(name, class),
                ControllerKind::GenericBluetoothHid
            );
        }
        assert_eq!(
            detect_bluetooth_controller_kind(b"Joy-Con (R)\0\0", class),
            ControllerKind::JoyConRight
        );
    }

    #[test]
    fn unknown_bluetooth_and_switch_reports_are_not_guessed() {
        assert!(
            map_bluetooth_hid_report(
                ControllerKind::GenericBluetoothHid,
                &[0x83, 0x20, 0, 128, 255, 128]
            )
            .is_none()
        );
        assert!(
            map_bluetooth_hid_report(
                ControllerKind::SwitchPro,
                &[0x3f, 0x41, 0x10, 8, 0, 128, 0, 128, 0, 128, 0, 128]
            )
            .is_none()
        );
    }
}
