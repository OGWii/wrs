//! HOME wireless settings presentation policy. SDK calls stay in the Wii adapter.

use crate::Key;
use ogc_controller::{ControllerKind, ControllerSource, RosterPlayer};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Family {
    WiiRemote,
    JoyCon,
    Xbox,
    Generic,
}

impl Family {
    pub const fn label(self) -> &'static str {
        match self {
            Self::WiiRemote => "Wii Remote",
            Self::JoyCon => "Switch / Joy-Con",
            Self::Xbox => "Xbox",
            Self::Generic => "Generic wireless",
        }
    }

    pub fn contains(self, player: RosterPlayer) -> bool {
        match self {
            Self::WiiRemote => crate::controller_dashboard::wii_remote_channel(player).is_some(),
            Self::JoyCon => matches!(
                player.kind,
                ControllerKind::JoyConLeft
                    | ControllerKind::JoyConRight
                    | ControllerKind::JoyConPair
                    | ControllerKind::SwitchPro
            ),
            Self::Xbox => {
                player.kind == ControllerKind::XboxOne
                    && matches!(player.id.source, ControllerSource::BluetoothHid(_))
            }
            Self::Generic => {
                matches!(player.id.source, ControllerSource::BluetoothHid(_))
                    && matches!(
                        player.kind,
                        ControllerKind::GenericBluetoothHid
                    )
            }
        }
    }
}

pub const IDLE_SECONDS: [u32; 5] = [0, 300, 600, 900, 1800];

pub fn idle_label(seconds: u32) -> &'static str {
    match seconds {
        0 => "Never",
        300 => "5 min",
        600 => "10 min",
        900 => "15 min",
        1800 => "30 min",
        _ => "Custom",
    }
}

pub fn step_idle(seconds: u32, forward: bool) -> u32 {
    let index = IDLE_SECONDS
        .iter()
        .position(|&value| value == seconds)
        .unwrap_or(1);
    IDLE_SECONDS[if forward {
        (index + 1).min(IDLE_SECONDS.len() - 1)
    } else {
        index.saturating_sub(1)
    }]
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Row {
    Family(Family),
    Idle,
    Rumble,
    Connect,
    Disconnect,
    Reconnect,
    Join,
    Split,
    DisconnectJoyCon { right: bool },
    Test,
    Back,
}

const FAMILIES: [Row; 5] = [
    Row::Family(Family::WiiRemote),
    Row::Family(Family::JoyCon),
    Row::Family(Family::Xbox),
    Row::Family(Family::Generic),
    Row::Back,
];
const WII: [Row; 7] = [
    Row::Idle,
    Row::Rumble,
    Row::Connect,
    Row::Disconnect,
    Row::Reconnect,
    Row::Test,
    Row::Back,
];
const JOYCON: &[Row] = &[
    Row::Idle,
    Row::Join,
    Row::Split,
    #[cfg(feature = "joycon-reconnect-probe")]
    Row::DisconnectJoyCon { right: false },
    #[cfg(feature = "joycon-reconnect-probe")]
    Row::DisconnectJoyCon { right: true },
    Row::Test,
    Row::Back,
];
const OTHER: [Row; 2] = [Row::Test, Row::Back];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Menu {
    pub family: Option<Family>,
    pub focus: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    None,
    Close,
    Use(Row, bool),
}

impl Menu {
    pub fn rows(self) -> &'static [Row] {
        match self.family {
            None => &FAMILIES,
            Some(Family::WiiRemote) => &WII,
            Some(Family::JoyCon) => JOYCON,
            Some(Family::Xbox | Family::Generic) => &OTHER,
        }
    }

    fn back(&mut self) -> Event {
        if let Some(family) = self.family.take() {
            self.focus = FAMILIES
                .iter()
                .position(|&row| row == Row::Family(family))
                .unwrap_or(0);
            Event::None
        } else {
            Event::Close
        }
    }

    pub fn update(
        &mut self,
        keys: impl IntoIterator<Item = Key, IntoIter: Clone>,
        pointer: Option<usize>,
        pointer_pressed: bool,
    ) -> Event {
        let keys = keys.into_iter();
        let pressed = |wanted| keys.clone().any(|key| key == wanted);
        if pressed(Key::Home) {
            return Event::Close;
        }
        if pressed(Key::Back) {
            return self.back();
        }
        let rows = self.rows();
        if pointer_pressed && let Some(index) = pointer.filter(|&i| i < rows.len()) {
            self.focus = index;
        } else if pressed(Key::Up) {
            self.focus = self.focus.saturating_sub(1);
        } else if pressed(Key::Down) {
            self.focus = (self.focus + 1).min(rows.len() - 1);
        }
        let row = rows[self.focus];
        if matches!(row, Row::Idle) {
            if pressed(Key::Left) {
                return Event::Use(row, false);
            }
            if pressed(Key::Right) {
                return Event::Use(row, true);
            }
        }
        if !(pointer_pressed && pointer.is_some() || !pointer_pressed && pressed(Key::Confirm)) {
            return Event::None;
        }
        match row {
            Row::Family(family) => {
                self.family = Some(family);
                self.focus = 0;
                Event::None
            }
            Row::Back => self.back(),
            _ => Event::Use(row, true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joycon_menu_changes_idle_in_both_directions() {
        let mut menu = Menu::default();
        assert_eq!(menu.update([], Some(1), true), Event::None);
        assert_eq!(menu.family, Some(Family::JoyCon));
        assert_eq!(menu.update([Key::Left], None, false), Event::Use(Row::Idle, false));
        assert_eq!(menu.update([Key::Right], None, false), Event::Use(Row::Idle, true));
    }

    #[test]
    fn idle_values_match_c_order_and_clamp() {
        assert_eq!(IDLE_SECONDS, [0, 300, 600, 900, 1800]);
        assert_eq!(step_idle(300, false), 0);
        assert_eq!(step_idle(0, false), 0);
        assert_eq!(step_idle(1800, true), 1800);
    }
    #[test]
    fn family_picker_and_back_keep_input_in_the_menu() {
        let mut menu = Menu::default();
        assert_eq!(menu.update([Key::Confirm], None, false), Event::None);
        assert_eq!(menu.family, Some(Family::WiiRemote));
        assert_eq!(menu.update([Key::Down], Some(0), false), Event::None);
        assert_eq!(menu.focus, 1);
        assert_eq!(menu.update([Key::Up], Some(1), false), Event::None);
        assert_eq!(menu.focus, 0);
        assert_eq!(
            menu.update([Key::Right], None, false),
            Event::Use(Row::Idle, true)
        );
        assert_eq!(menu.update([Key::Back], None, false), Event::None);
        assert_eq!(menu.update([], Some(2), true), Event::None);
        assert_eq!(menu.family, Some(Family::Xbox));
        assert_eq!(
            menu.update([Key::Confirm], None, false),
            Event::Use(Row::Test, true)
        );
        assert_eq!(menu.update([Key::Home], None, false), Event::Close);
    }
}
