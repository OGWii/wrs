use crate::{Buttons, ControllerId, ControllerKind, ControllerSource, ControllerState};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RosterPlayer {
    pub id: ControllerId,
    pub kind: ControllerKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RosterAction {
    None,
    Ready,
    Back,
    FindRemotes,
    FindPads,
}

#[derive(Default)]
pub struct ControllerRoster {
    slots: [Option<RosterPlayer>; 4],
    automatic_wii_remotes: bool,
    automatic_joycons: bool,
}

impl ControllerRoster {
    /// Auto-assign connected native Wii Remotes after reserving GameCube ports.
    pub const fn with_automatic_wii_remotes() -> Self {
        Self {
            slots: [None; 4],
            automatic_wii_remotes: true,
            automatic_joycons: false,
        }
    }

    /// Automatically seat Joy-Cons, preserving GameCube and native Wii Remote priority.
    pub const fn with_automatic_joycons(mut self) -> Self {
        self.automatic_joycons = true;
        self
    }

    pub const fn slots(&self) -> &[Option<RosterPlayer>; 4] {
        &self.slots
    }

    /// Keep live assignments, reserving each connected GameCube port first.
    pub fn sync_presence(
        &mut self,
        controllers: impl Iterator<Item = (ControllerId, ControllerState)> + Clone,
    ) {
        for slot in &mut self.slots {
            if let Some(player) = slot
                && !controllers
                    .clone()
                    .any(|(id, state)| id == player.id && state.connected)
            {
                *slot = None;
            }
        }
        for (id, state) in controllers.clone() {
            if let ControllerSource::GameCube(port) = id.source
                && state.connected
                && let Some(slot) = self.slots.get_mut(usize::from(port))
            {
                *slot = Some(RosterPlayer {
                    id,
                    kind: state.kind,
                });
            }
        }
        if self.automatic_wii_remotes {
            for (id, state) in controllers.clone() {
                if state.connected && is_native_remote(id, state) {
                    self.admit(id, state.kind);
                }
            }
        }
        if self.automatic_joycons {
            for (id, state) in controllers {
                if state.connected && is_joycon(id, state) {
                    self.admit(id, state.kind);
                }
            }
        }
    }

    fn admit(&mut self, id: ControllerId, kind: ControllerKind) {
        if !self.slots.iter().flatten().any(|player| player.id == id)
            && let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none())
        {
            *slot = Some(RosterPlayer { id, kind });
        }
    }

    /// Apply one snapshot of player input while the roster has focus.
    pub fn update(
        &mut self,
        controllers: impl Iterator<Item = (ControllerId, ControllerState)> + Clone,
    ) -> RosterAction {
        self.sync_presence(controllers.clone());
        let mut action = RosterAction::None;
        for (id, state) in controllers.filter(|(_, state)| state.connected) {
            if state.buttons_down.contains(Buttons::HOME) {
                return RosterAction::Back;
            }
            if let Some(slot) = self
                .slots
                .iter_mut()
                .find(|slot| slot.is_some_and(|p| p.id == id))
            {
                let (ready, leave) = match state.kind {
                    ControllerKind::JoyConLeft | ControllerKind::JoyConRight => {
                        (Buttons::SL, Buttons::SR)
                    }
                    _ => (Buttons::START, Buttons::B),
                };
                if state.buttons_down.contains(leave) && !joins(state) {
                    if matches!(id.source, ControllerSource::GameCube(_))
                        || (self.automatic_wii_remotes && is_native_remote(id, state))
                        || (self.automatic_joycons && is_joycon(id, state))
                    {
                        return RosterAction::Back;
                    }
                    *slot = None;
                } else if state.buttons_down.contains(ready) && !joins(state) {
                    action = RosterAction::Ready;
                }
            } else if !matches!(id.source, ControllerSource::GameCube(_)) && joins(state) {
                self.admit(id, state.kind);
            } else if state.buttons_down.contains(Buttons::B)
                && self.slots.iter().all(Option::is_none)
            {
                return RosterAction::Back;
            }

            if action != RosterAction::Ready {
                if state.buttons_down.contains(Buttons::UP) {
                    action = RosterAction::FindRemotes;
                } else if state.buttons_down.contains(Buttons::DOWN) {
                    action = RosterAction::FindPads;
                }
            }
        }
        if action == RosterAction::Ready && self.slots.iter().all(Option::is_none) {
            RosterAction::None
        } else {
            action
        }
    }
}

fn is_native_remote(id: ControllerId, state: ControllerState) -> bool {
    matches!(id.source, ControllerSource::WiiBluetooth(0..=3))
        && matches!(
            state.kind,
            ControllerKind::WiiRemote | ControllerKind::WiiClassic
        )
}

fn is_joycon(id: ControllerId, state: ControllerState) -> bool {
    matches!(
        (id.source, state.kind),
        (ControllerSource::BluetoothHid(_), ControllerKind::JoyConLeft | ControllerKind::JoyConRight)
        | (ControllerSource::BluetoothHidPair(_, _), ControllerKind::JoyConPair)
    )
}

fn joins(state: ControllerState) -> bool {
    let chord = match state.kind {
        ControllerKind::WiiRemote => Buttons::X | Buttons::Y,
        ControllerKind::JoyConLeft | ControllerKind::JoyConRight => Buttons::SL | Buttons::SR,
        _ => Buttons::L | Buttons::R,
    };
    (state.buttons & chord) == chord && state.buttons_down.contains(chord)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(
        source: ControllerSource,
        generation: u32,
        held: Buttons,
        down: Buttons,
    ) -> (ControllerId, ControllerState) {
        (
            ControllerId { source, generation },
            ControllerState {
                source,
                kind: if matches!(source, ControllerSource::GameCube(_)) {
                    ControllerKind::GameCube
                } else {
                    ControllerKind::WiiRemote
                },
                connected: true,
                buttons: held,
                buttons_down: down,
                ..ControllerState::empty()
            },
        )
    }

    #[test]
    fn wired_ports_are_reserved_before_wireless_joins() {
        let mut roster = ControllerRoster::default();
        let chord = Buttons::X | Buttons::Y;
        let remote = input(ControllerSource::WiiBluetooth(0), 1, chord, chord);
        let wired = input(
            ControllerSource::GameCube(0),
            1,
            Buttons::empty(),
            Buttons::empty(),
        );
        roster.update([remote, wired].into_iter());
        assert_eq!(roster.slots()[0].unwrap().id, wired.0);
        assert_eq!(roster.slots()[1].unwrap().id, remote.0);

        let wired_back = input(ControllerSource::GameCube(0), 1, Buttons::B, Buttons::B);
        assert_eq!(
            roster.update([remote, wired_back].into_iter()),
            RosterAction::Back
        );
        assert_eq!(roster.slots()[0].unwrap().id, wired.0);

        let third = input(
            ControllerSource::GameCube(2),
            1,
            Buttons::empty(),
            Buttons::empty(),
        );
        roster.sync_presence([remote, third].into_iter());
        assert_eq!(roster.slots()[0], None);
        assert_eq!(roster.slots()[1].unwrap().id, remote.0);
        assert_eq!(roster.slots()[2].unwrap().id, third.0);
    }

    #[test]
    fn hotplug_evicts_only_the_wireless_player_in_that_port() {
        let mut roster = ControllerRoster::default();
        let chord = Buttons::X | Buttons::Y;
        let first = input(ControllerSource::WiiBluetooth(0), 1, chord, chord);
        let second = input(ControllerSource::WiiBluetooth(1), 1, chord, chord);
        roster.update([first, second].into_iter());

        let wired = input(
            ControllerSource::GameCube(0),
            1,
            Buttons::empty(),
            Buttons::empty(),
        );
        roster.sync_presence([first, second, wired].into_iter());
        assert_eq!(roster.slots()[0].unwrap().id, wired.0);
        assert_eq!(roster.slots()[1].unwrap().id, second.0);
        assert_eq!(roster.slots()[2], None);

        let replaced = input(
            ControllerSource::WiiBluetooth(1),
            2,
            chord,
            Buttons::empty(),
        );
        roster.update([wired, replaced].into_iter());
        assert_eq!(roster.slots()[1], None);
        let newly_pressed = input(ControllerSource::WiiBluetooth(1), 2, chord, Buttons::X);
        roster.update([wired, newly_pressed].into_iter());
        assert_eq!(roster.slots()[1].unwrap().id, newly_pressed.0);
    }

    #[test]
    fn automatic_remote_joins_without_a_chord_and_moves_for_hotplug() {
        let mut roster = ControllerRoster::with_automatic_wii_remotes();
        let no = Buttons::empty();
        let remote = input(ControllerSource::WiiBluetooth(0), 1, no, no);
        let wired = input(ControllerSource::GameCube(0), 1, no, no);
        roster.sync_presence([remote].into_iter());
        assert_eq!(roster.slots()[0].unwrap().id, remote.0);
        roster.sync_presence([remote, wired].into_iter());
        assert_eq!(roster.slots()[0].unwrap().id, wired.0);
        assert_eq!(roster.slots()[1].unwrap().id, remote.0);
        let back = input(ControllerSource::WiiBluetooth(0), 1, Buttons::B, Buttons::B);
        assert_eq!(roster.update([wired, back].into_iter()), RosterAction::Back);
        assert_eq!(roster.slots()[1].unwrap().id, remote.0);
        roster.sync_presence([wired].into_iter());
        assert!(roster.slots()[1].is_none());
        let replacement = input(ControllerSource::WiiBluetooth(0), 2, no, no);
        roster.sync_presence([wired, replacement].into_iter());
        assert_eq!(roster.slots()[1].unwrap().id, replacement.0);
    }

    #[test]
    fn automatic_joycons_use_two_slots_until_joined_and_never_evict_gamecube() {
        let mut roster = ControllerRoster::with_automatic_wii_remotes().with_automatic_joycons();
        let no = Buttons::empty();
        let wired = input(ControllerSource::GameCube(0), 1, no, no);
        let joy = |source, kind| {
            let (id, state) = input(source, 1, no, no);
            (id, ControllerState { kind, ..state })
        };
        let left = joy(ControllerSource::BluetoothHid(0), ControllerKind::JoyConLeft);
        let right = joy(ControllerSource::BluetoothHid(1), ControllerKind::JoyConRight);
        roster.sync_presence([wired, left, right].into_iter());
        assert_eq!(roster.slots().map(|s| s.map(|p| p.id)),
            [Some(wired.0), Some(left.0), Some(right.0), None]);
        let pair = joy(ControllerSource::BluetoothHidPair(0, 1), ControllerKind::JoyConPair);
        roster.sync_presence([wired, pair].into_iter());
        assert_eq!(roster.slots().map(|s| s.map(|p| p.id)),
            [Some(wired.0), Some(pair.0), None, None]);
        let full = (0..4).map(|port| input(ControllerSource::GameCube(port), 1, no, no));
        roster.sync_presence(full.chain([pair]));
        for (port, slot) in roster.slots().iter().enumerate() {
            assert_eq!(slot.unwrap().id.source, ControllerSource::GameCube(port as u8));
        }
    }

    #[test]
    fn a_full_wired_roster_has_no_wireless_slot() {
        let mut roster = ControllerRoster::default();
        let wired = (0..4).map(|port| {
            input(
                ControllerSource::GameCube(port),
                1,
                Buttons::empty(),
                Buttons::empty(),
            )
        });
        let chord = Buttons::X | Buttons::Y;
        let remote = input(ControllerSource::WiiBluetooth(0), 1, chord, chord);
        roster.update(wired.chain(core::iter::once(remote)));
        for (port, slot) in roster.slots().iter().enumerate() {
            assert_eq!(
                slot.unwrap().id.source,
                ControllerSource::GameCube(port as u8)
            );
        }
    }
}
