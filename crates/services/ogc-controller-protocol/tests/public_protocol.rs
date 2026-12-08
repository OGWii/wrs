use ogc_controller_protocol::{
    Axes, Buttons, ControllerKind, gamecube_usb, hid, reports, switch, xbox_report,
};

#[test]
fn callers_share_decoders_without_a_console_transport() {
    let mut xbox = [0; 17];
    xbox[0] = 1;
    xbox[1..3].copy_from_slice(&[0x34, 0x92]);
    xbox[3..5].copy_from_slice(&[0x00, 0x80]);
    assert!(matches!(
        xbox_report::decode(&xbox),
        Some(xbox_report::XboxInput::State {
            sticks: [4660, 0, _, _],
            ..
        })
    ));
    assert_eq!(
        reports::map_bluetooth_hid_report(ControllerKind::XboxOne, &xbox)
            .unwrap()
            .axes
            .left_x,
        4660
    );

    let joycon = [0x30, 0, 0, 0x08, 0, 0, 0x34, 0x12, 0, 0, 0, 0];
    assert_eq!(
        switch::parse_switch_standard_report(&joycon)
            .unwrap()
            .left_stick_x,
        0x234
    );
    assert!(
        reports::map_switch_hid_report_calibrated(
            ControllerKind::JoyConLeft,
            &joycon,
            switch::SwitchCalibration::default()
        )
        .is_err()
    );

    let mut gc = [0; 37];
    gc[0] = 0x21;
    gc[1..10].copy_from_slice(&[0x10, 1, 0, 0x80, 0x80, 0x80, 0x80, 0, 0]);
    let ports = gamecube_usb::decode_usb_gamecube_adapter_report(&gc).unwrap();
    assert_eq!(ports[0].buttons, Buttons::A);
    assert_eq!(ports[0].axes, Axes::default());
    assert!(!ports[1].connected);
    assert_eq!(
        hid::HidReportMap::parse(&[]).err(),
        Some(hid::HidError::EmptyDescriptor)
    );
}
