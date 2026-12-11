use ogc_controller::{
    Buttons as B, ControllerKind as Kind, ControllerSnapshot, ControllerSource as Source,
    ControllerState,
};
use ogc_home_overlay::{
    PlayerOrderMenu, XfbMenuCanvas,
    menu_canvas::{Color, MenuCanvas, Rect},
};

fn frame(kind: Kind, held: B, down: B) -> ControllerSnapshot {
    let mut snapshot = ControllerSnapshot::empty();
    snapshot.push(ControllerState {
        source: match kind {
            Kind::GameCube => Source::GameCube(0),
            Kind::WiiRemote | Kind::WiiClassic => Source::WiiBluetooth(0),
            Kind::GenericUsbHid => Source::UsbHid(0),
            Kind::JoyConPair => Source::BluetoothHidPair(0, 1),
            _ => Source::BluetoothHid(0),
        },
        kind,
        connected: true,
        buttons: held,
        buttons_down: down,
        ..ControllerState::empty()
    });
    snapshot
}

#[test]
fn player_order_uses_grip_actions_and_consumes_close_until_release() {
    let z = B::empty();
    for (kind, home, yes, no) in [
        (Kind::GameCube, B::START | B::Z, B::A, B::B),
        (Kind::WiiRemote, B::HOME, B::A, B::B),
        (Kind::WiiClassic, B::HOME, B::A, B::B),
        (Kind::WiiUPro, B::HOME, B::A, B::B),
        (Kind::JoyConLeft, B::CAPTURE, B::DOWN, B::LEFT),
        (Kind::JoyConRight, B::HOME, B::X, B::A),
        (Kind::JoyConPair, B::HOME, B::A, B::B),
        (Kind::SwitchPro, B::HOME, B::A, B::B),
        (Kind::XboxOne, B::START | B::SELECT, B::A, B::B),
        (Kind::GenericUsbHid, B::START | B::SELECT, B::A, B::B),
        (Kind::GenericBluetoothHid, B::HOME, B::A, B::B),
    ] {
        let mut menu = PlayerOrderMenu::default();
        for close in [yes, no, home] {
            assert!(!menu.update(&frame(kind, yes, yes)));
            assert!(!menu.update(&frame(kind, home, z)));
            assert!(menu.update(&frame(kind, home, home)));
            assert!(menu.update(&frame(kind, home | yes, yes)));
            assert!(menu.is_open(), "{kind:?}");
            assert!(menu.update(&frame(kind, z, z)));
            assert!(menu.update(&frame(kind, B::SL | B::SR, B::SL)));
            assert!(menu.is_open());
            assert!(menu.update(&frame(kind, close, close)));
            assert!(!menu.is_open(), "{kind:?}");
            assert_eq!(menu.applied_order(), None, "no identified selection");
            assert!(menu.update(&frame(kind, close, z)));
            assert!(!menu.update(&frame(kind, z, z)));
            assert!(!menu.update(&frame(kind, yes, yes)));
        }
    }
}

#[test]
fn player_order_ignores_cross_player_home_and_disconnected_devices() {
    let mut menu = PlayerOrderMenu::default();
    let mut split = frame(Kind::GameCube, B::START, B::START);
    split.push(ControllerState {
        source: Source::GameCube(1),
        ..frame(Kind::GameCube, B::Z, B::Z).controllers()[0]
    });
    split.push(ControllerState {
        connected: false,
        ..frame(Kind::WiiRemote, B::HOME, B::HOME).controllers()[0]
    });
    assert!(!menu.update(&split));
    assert!(menu.update(&frame(Kind::GameCube, B::START | B::Z, B::Z)));
}

#[test]
fn xfb_clips_pairs_preserves_padding_and_draws_only_while_open() {
    const BLACK: u32 = 0x10801080;
    let mut buffer = vec![BLACK; 321 * 480];
    assert!(XfbMenuCanvas::new(&mut buffer, 639, 480, 321).is_none());
    assert!(XfbMenuCanvas::new(&mut buffer, 640, 480, 319).is_none());
    assert!(XfbMenuCanvas::new(&mut buffer, 640, 481, 321).is_none());
    assert!(XfbMenuCanvas::new(&mut buffer, 640, 480, usize::MAX).is_none());
    let mut menu = PlayerOrderMenu::default();
    let draw = |menu: &PlayerOrderMenu, data: &mut [u32]| {
        menu.draw(&mut XfbMenuCanvas::new(data, 640, 480, 321).unwrap())
    };
    draw(&menu, &mut buffer);
    assert!(buffer.iter().all(|p| *p == BLACK));
    assert!(menu.update(&frame(Kind::WiiRemote, B::HOME, B::HOME)));
    draw(&menu, &mut buffer);
    assert!(buffer.iter().filter(|p| **p != BLACK).count() > 80_000);
    assert!(buffer.chunks(321).all(|row| row[320] == BLACK));
    let mut canvas = XfbMenuCanvas::new(&mut buffer, 640, 480, 321).unwrap();
    canvas.fill(
        Rect {
            x: -2.0,
            y: 0.0,
            width: 3.0,
            height: 1.0,
        },
        Color::rgb(255, 255, 255),
    );
    canvas.fill(
        Rect {
            x: 638.0,
            y: 479.0,
            width: 30.0,
            height: 99.0,
        },
        Color::rgb(255, 0, 0),
    );
    assert_eq!(buffer[0], 0xeb801080);
    assert_eq!(buffer[479 * 321 + 319], 0x525a52f0);
    assert_eq!(buffer[479 * 321 + 320], BLACK);
}

#[test]
fn player_order_waits_for_centered_sticks_and_button_release_edges() {
    let mut menu = PlayerOrderMenu::default();
    let z = B::empty();
    for kind in [Kind::WiiRemote, Kind::SwitchPro] {
        assert!(!menu.update(&frame(kind, z, z)));
        assert!(!menu.update(&frame(kind, B::A, B::A)));
    }
    assert!(menu.update(&frame(Kind::GenericUsbHid, B::START | B::SELECT, B::SELECT)));
    assert!(menu.update(&frame(Kind::GenericUsbHid, z, z)));
    assert!(menu.update(&frame(Kind::GenericUsbHid, B::B, B::B)));
    assert!(!menu.is_open());
    let wait = |up, left_x, right_y| {
        let mut sample = ControllerSnapshot::empty();
        sample.push(ControllerState {
            buttons_up: up,
            axes: ogc_controller::Axes {
                left_x,
                right_y,
                ..Default::default()
            },
            ..frame(Kind::GenericUsbHid, z, z).controllers()[0]
        });
        sample
    };
    assert!(menu.update(&wait(B::B, 0, 0)));
    assert!(menu.update(&wait(z, i16::MIN, 0)));
    assert!(menu.update(&wait(z, 0, 8192)));
    assert!(!menu.update(&wait(z, 80, -80)));
}
