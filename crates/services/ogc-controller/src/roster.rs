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
}

impl ControllerRoster {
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
        for (id, state) in controllers {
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
                    if matches!(id.source, ControllerSource::GameCube(_)) {
                        return RosterAction::Back;
                    }
                    *slot = None;
                } else if state.buttons_down.contains(ready) && !joins(state) {
                    action = RosterAction::Ready;
                }
            } else if !matches!(id.source, ControllerSource::GameCube(_)) && joins(state) {
                if let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none()) {
                    *slot = Some(RosterPlayer {
                        id,
                        kind: state.kind,
                    });
                }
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
