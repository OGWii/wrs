//! Project one identified device at a time. Session tokens select prompts;
//! the full source + generation decides who is allowed to play.
use crate::session::{self, Session};
use ogc_controller::{
    Buttons, ControllerId, ControllerKind, ControllerState, DigitalStickMapper,
    MAX_BLUETOOTH_HID_CONTROLLERS, MAX_USB_CONTROLLERS, StickDirectionError, StickDirectionSample,
};
use ogc_home_overlay::{Key, joycon_menu::JoyConMenuProfile};

const MAX_HALVES: usize = MAX_BLUETOOTH_HID_CONTROLLERS + MAX_USB_CONTROLLERS;

#[derive(Default)]
pub struct InputRouter {
    owner: Option<ControllerId>,
    sticks: DigitalStickMapper<MAX_HALVES>,
}

impl InputRouter {
    pub fn step(
        &mut self,
        game: &mut Session,
        now: u64,
        devices: impl Iterator<Item = (ControllerId, ControllerState)> + Clone,
    ) -> Result<session::Events, StickDirectionError> {
        let devices = devices.filter(|(_, p)| p.connected);
        let mut samples = [StickDirectionSample {
            id: ControllerId {
                source: ogc_controller::ControllerSource::Unknown,
                generation: 0,
            },
            x: 0,
            y: 0,
            threshold: 8192,
        }; MAX_HALVES];
        let mut count = 0;
        for (id, p) in devices.clone() {
            let Some(grip) = JoyConMenuProfile::for_kind(p.kind) else {
                continue;
            };
            let (x, y) = grip.stick(p.axes);
            let sample = samples
                .get_mut(count)
                .ok_or(StickDirectionError::Capacity {
                    samples: count + 1,
                    capacity: MAX_HALVES,
                })?;
            *sample = StickDirectionSample {
                id,
                x,
                y,
                threshold: 8192,
            };
            count += 1;
        }
        let sticks = self.sticks.map(&samples[..count])?;
        let mut input = None;
        let mut owner_connected = false;
        for (id, p) in devices {
            if self.owner.is_some_and(|owner| owner != id) {
                continue;
            }
            owner_connected = true;
            let sideways = game.data.settings.sideways;
            let mut down = keys(p.kind, p.buttons_down, sideways);
            if let Some(stick) = sticks.states().find(|s| s.id == id) {
                down |= button_bits(stick.action_down.to_buttons());
            }
            // A+B (or sideways equivalents) must never submit an answer.
            let answers = session::A | session::B;
            if (keys(p.kind, p.buttons, sideways) | down) & answers == answers {
                down &= !answers;
            }
            if down != 0 {
                self.owner = Some(id);
                let prompt = if p.kind == ControllerKind::WiiRemote {
                    4
                } else {
                    0
                };
                input = Some((prompt, down));
                break;
            }
        }
        let events = game.step(now, input, owner_connected);
        if game.owner.is_none() {
            self.owner = None;
        }
        Ok(events)
    }
}

fn keys(kind: ControllerKind, buttons: Buttons, sideways: bool) -> u16 {
    let Some(grip) = JoyConMenuProfile::for_kind(kind) else {
        return session::controls(
            button_bits(buttons),
            kind == ControllerKind::WiiRemote,
            sideways,
        );
    };
    let mut bits = if buttons.contains(Buttons::START | Buttons::SELECT) {
        session::REPEAT
    } else {
        0
    };
    for key in grip.keys(buttons) {
        bits |= match key {
            Key::Confirm => session::A,
            Key::Back => session::B,
            Key::Home => session::MENU,
            _ => 0,
        };
    }
    bits
}

fn button_bits(buttons: Buttons) -> u16 {
    let mut bits = 0;
    for (button, bit) in [
        (Buttons::UP, session::UP),
        (Buttons::DOWN, session::DOWN),
        (Buttons::LEFT, session::LEFT),
        (Buttons::RIGHT, session::RIGHT),
        (Buttons::A, session::A),
        (Buttons::B, session::B),
        (Buttons::START, session::MENU),
        (Buttons::SELECT, session::REPEAT),
        (Buttons::Z, session::REPEAT),
        (Buttons::X, session::ONE),
        (Buttons::Y, session::TWO),
    ] {
        if buttons.contains(button) {
            bits |= bit;
        }
    }
    bits
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{save::Data, session::Screen};
    use ogc_controller::{Axes, ControllerSource};

    fn pad(
        kind: ControllerKind,
        source: ControllerSource,
        down: Buttons,
    ) -> (ControllerId, ControllerState) {
        (
            ControllerId {
                source,
                generation: 1,
            },
            ControllerState {
                kind,
                source,
                connected: true,
                buttons: down,
                buttons_down: down,
                ..ControllerState::empty()
            },
        )
    }

    #[test]
    fn supported_controllers_can_select_but_not_submit_a_two_button_answer() {
        use ControllerKind::*;
        use ControllerSource as S;
        for (kind, source, yes, no) in [
            (GameCube, S::GameCube(2), Buttons::A, Buttons::B),
            (
                GameCube,
                S::UsbGameCube {
                    adapter_slot: 1,
                    port: 3,
                },
                Buttons::A,
                Buttons::B,
            ),
            (WiiRemote, S::WiiBluetooth(0), Buttons::A, Buttons::B),
            (WiiClassic, S::WiiBluetooth(1), Buttons::A, Buttons::B),
            (JoyConLeft, S::BluetoothHid(0), Buttons::DOWN, Buttons::LEFT),
            (JoyConRight, S::BluetoothHid(1), Buttons::X, Buttons::A),
            (
                JoyConPair,
                S::BluetoothHidPair(0, 1),
                Buttons::A,
                Buttons::B,
            ),
            (SwitchPro, S::BluetoothHid(2), Buttons::A, Buttons::B),
            (XboxOne, S::BluetoothHid(3), Buttons::A, Buttons::B),
            (GenericUsbHid, S::UsbHid(1), Buttons::A, Buttons::B),
        ] {
            let (id, mut device) = pad(kind, source, yes);
            let mut input = InputRouter::default();
            let mut game = Session::new(Data::default(), 0);
            device.buttons |= no;
            input
                .step(&mut game, 1, [(id, device)].into_iter())
                .unwrap();
            assert_eq!(game.screen, Screen::Title);
            device.buttons = yes;
            input
                .step(&mut game, 2, [(id, device)].into_iter())
                .unwrap();
            assert_eq!(game.screen, Screen::Playing, "{kind:?}");
        }
    }
    #[test]
    fn generation_change_pauses_even_on_same_source_and_ignores_other_players() {
        let (id, p) = pad(
            ControllerKind::SwitchPro,
            ControllerSource::BluetoothHid(0),
            Buttons::A,
        );
        let other = pad(
            ControllerKind::XboxOne,
            ControllerSource::BluetoothHid(1),
            Buttons::START,
        );
        let mut input = InputRouter::default();
        let mut game = Session::new(Data::default(), 0);
        input.step(&mut game, 1, [(id, p)].into_iter()).unwrap();
        let neutral = ControllerState {
            buttons: Buttons::empty(),
            buttons_down: Buttons::empty(),
            ..p
        };
        input
            .step(&mut game, 2, [other, (id, neutral)].into_iter())
            .unwrap();
        assert_eq!(game.screen, Screen::Playing);
        input
            .step(
                &mut game,
                3,
                [(
                    ControllerId {
                        generation: 2,
                        ..id
                    },
                    p,
                )]
                .into_iter(),
            )
            .unwrap();
        assert_eq!(game.screen, Screen::Pause);
        assert_eq!(game.owner, None);
    }
    #[test]
    fn sideways_stick_uses_one_direction_edge_and_remote_setting_does_not_rotate_a_classic() {
        let mut input = InputRouter::default();
        let mut game = Session::new(Data::default(), 0);
        let (id, mut p) = pad(
            ControllerKind::JoyConLeft,
            ControllerSource::BluetoothHid(0),
            Buttons::empty(),
        );
        input.step(&mut game, 1, [(id, p)].into_iter()).unwrap();
        p.axes = Axes {
            left_x: -16000,
            ..Default::default()
        };
        for tick in [2, 3] {
            input.step(&mut game, tick, [(id, p)].into_iter()).unwrap();
        }
        assert_eq!(game.selection, 1);
        let (_, p) = pad(
            ControllerKind::WiiClassic,
            ControllerSource::WiiBluetooth(0),
            Buttons::A,
        );
        assert_eq!(keys(p.kind, p.buttons, true), session::A);
        assert_eq!(
            keys(ControllerKind::WiiRemote, Buttons::Y, true),
            session::A
        );
    }
}
