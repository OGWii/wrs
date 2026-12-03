use ogc_controller::{Buttons, ControllerId, ControllerKind, ControllerState};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Player {
    pub id: ControllerId,
    pub kind: ControllerKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    None,
    Ready,
    Back,
    FindRemotes,
    FindPads,
}

#[derive(Default)]
pub(crate) struct JoinMenu {
    pub slots: [Option<Player>; 4],
}

impl JoinMenu {
    pub fn update(
        &mut self,
        controllers: impl Iterator<Item = (ControllerId, ControllerState)> + Clone,
    ) -> Action {
        for slot in &mut self.slots {
            if let Some(player) = slot
                && !controllers.clone().any(|(id, _)| id == player.id)
            {
                *slot = None;
            }
        }

        let mut action = Action::None;
        for (id, state) in controllers {
            if state.buttons_down.contains(Buttons::HOME) {
                return Action::Back;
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
                    *slot = None;
                } else if state.buttons_down.contains(ready) && !joins(state) {
                    action = Action::Ready;
                }
            } else if joins(state) {
                if let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none()) {
                    *slot = Some(Player {
                        id,
                        kind: state.kind,
                    });
                }
            } else if state.buttons_down.contains(Buttons::B)
                && self.slots.iter().all(Option::is_none)
            {
                return Action::Back;
            }

            if action != Action::Ready {
                if state.buttons_down.contains(Buttons::UP) {
                    action = Action::FindRemotes;
                } else if state.buttons_down.contains(Buttons::DOWN) {
                    action = Action::FindPads;
                }
            }
        }
        if action == Action::Ready && self.slots.iter().all(Option::is_none) {
            Action::None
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
    use ogc_controller::ControllerSource;

    fn pad(
        port: u8,
        generation: u32,
        held: Buttons,
        down: Buttons,
    ) -> (ControllerId, ControllerState) {
        let source = ControllerSource::GameCube(port);
        (
            ControllerId { source, generation },
            ControllerState {
                source,
                kind: ControllerKind::GameCube,
                connected: true,
                buttons: held,
                buttons_down: down,
                ..ControllerState::empty()
            },
        )
    }

    #[test]
    fn join_needs_both_triggers_and_an_edge() {
        let mut menu = JoinMenu::default();
        let chord = Buttons::L | Buttons::R;
        menu.update([pad(0, 1, Buttons::L, Buttons::L)].into_iter());
        menu.update([pad(0, 1, chord, Buttons::empty())].into_iter());
        assert_eq!(menu.slots, [None; 4]);
        menu.update([pad(0, 1, chord, Buttons::R)].into_iter());
        menu.update([pad(0, 1, chord, Buttons::L)].into_iter());
        assert_eq!(menu.slots.iter().flatten().count(), 1);
    }

    #[test]
    fn roster_keeps_other_slots_and_drops_replaced_devices() {
        let mut menu = JoinMenu::default();
        let chord = Buttons::L | Buttons::R;
        let first = pad(0, 1, chord, chord);
        let second = pad(1, 1, chord, chord);
        menu.update([first, second].into_iter());
        assert_eq!(menu.slots[0].unwrap().id, first.0);
        assert_eq!(menu.slots[1].unwrap().id, second.0);

        let replaced = pad(0, 2, Buttons::START, Buttons::START);
        assert_eq!(menu.update([replaced, second].into_iter()), Action::None);
        assert_eq!(menu.slots[0], None);
        assert_eq!(menu.slots[1].unwrap().id, second.0);

        let ready = pad(1, 1, Buttons::START, Buttons::START);
        assert_eq!(menu.update([ready].into_iter()), Action::Ready);
        let leave = pad(1, 1, Buttons::B, Buttons::B);
        assert_eq!(menu.update([leave].into_iter()), Action::None);
        assert_eq!(menu.slots, [None; 4]);
        assert_eq!(menu.update([leave].into_iter()), Action::Back);
    }

    #[test]
    fn four_slots_and_wii_remote_chord() {
        let mut menu = JoinMenu::default();
        let chord = Buttons::L | Buttons::R;
        let pads = core::array::from_fn::<_, 5, _>(|i| pad(i as u8, 1, chord, chord));
        menu.update(pads.into_iter());
        assert!(menu.slots.iter().all(Option::is_some));
        assert!(menu.slots.iter().flatten().all(|p| p.id != pads[4].0));

        let (id, mut remote) = pad(0, 2, Buttons::X | Buttons::Y, Buttons::Y);
        remote.kind = ControllerKind::WiiRemote;
        assert_eq!(menu.update([(id, remote)].into_iter()), Action::None);
        assert_eq!(menu.slots[0].unwrap().kind, ControllerKind::WiiRemote);
    }
}
