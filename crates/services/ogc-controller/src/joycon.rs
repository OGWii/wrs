//! Joy-Con pairing and player-light policy, independent of the Wii radio.
use crate::{Buttons, ControllerKind, ControllerSource, ControllerState, RosterPlayer};

pub(crate) fn single_chord(state: ControllerState) -> bool {
    state.connected && state.buttons.contains(Buttons::SL | Buttons::SR)
}

pub(crate) fn join_chord(
    states: impl Iterator<Item = (usize, ControllerState)> + Clone,
) -> Option<(usize, usize)> {
    let select = |l, r| {
        let (mut left, mut right) = (None, None);
        for (slot, state) in states.clone().filter(|(_, state)| state.connected && !single_chord(*state)) {
            let candidate = match state.kind {
                ControllerKind::JoyConLeft if state.buttons.contains(l) => &mut left,
                ControllerKind::JoyConRight if state.buttons.contains(r) => &mut right,
                _ => continue,
            };
            if candidate.replace(slot).is_some() {
                return None; // More than one possible left or right: don't guess.
            }
        }
        left.zip(right)
    };
    match (select(Buttons::L, Buttons::R), select(Buttons::ZL, Buttons::ZR)) {
        (Some(first), Some(second)) if first != second => None,
        (a, b) => a.or(b),
    }
}

/// Switch players 1 through 4 use one through four consecutive lights.
pub(crate) fn switch_player_light_mask(player: usize) -> u8 {
    [0x01, 0x03, 0x07, 0x0f].get(player).copied().unwrap_or(0)
}

pub(crate) fn roster_light_masks<const N: usize>(roster: &[Option<RosterPlayer>; 4]) -> [u8; N] {
    let mut masks = [0; N];
    for (index, player) in roster.iter().enumerate() {
        let Some(player) = player else { continue };
        let mut set = |slot: u8| {
            if let Some(mask) = masks.get_mut(usize::from(slot)) {
                *mask = switch_player_light_mask(index);
            }
        };
        match player.id.source {
            ControllerSource::BluetoothHid(slot) => set(slot),
            ControllerSource::BluetoothHidPair(left, right) => {
                set(left);
                set(right);
            }
            _ => {}
        }
    }
    masks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ControllerId;

    fn half(kind: ControllerKind, buttons: Buttons) -> ControllerState {
        ControllerState {
            kind,
            buttons,
            connected: true,
            ..ControllerState::empty()
        }
    }

    #[test]
    fn only_unambiguous_l_and_r_on_different_live_halves_join() {
        use ControllerKind::{JoyConLeft, JoyConRight};
        let left = half(JoyConLeft, Buttons::L);
        let right = half(JoyConRight, Buttons::R);
        assert_eq!(
            join_chord([(4, left), (1, right)].into_iter()),
            Some((4, 1))
        );
        assert_eq!(
            join_chord([(4, left), (1, right), (2, left)].into_iter()),
            None
        );
        assert_eq!(
            join_chord([(4, left), (1, half(JoyConRight, Buttons::ZR))].into_iter()),
            None
        );
        assert_eq!(
            join_chord([(4, half(JoyConLeft, Buttons::ZL)), (1, right)].into_iter()),
            None
        );
        assert_eq!(
            join_chord([(4, half(JoyConLeft, Buttons::ZL)), (1, half(JoyConRight, Buttons::ZR))].into_iter()),
            Some((4, 1))
        );
        let rail = half(JoyConLeft, Buttons::L | Buttons::SL | Buttons::SR);
        assert!(single_chord(rail));
        assert_eq!(join_chord([(4, rail), (1, right)].into_iter()), None);
        let stale = ControllerState {
            connected: false,
            ..right
        };
        assert_eq!(join_chord([(4, left), (1, stale)].into_iter()), None);
    }

    #[test]
    fn both_halves_share_a_player_pattern_and_unassigned_lights_are_off() {
        let entry = |source| {
            Some(RosterPlayer {
                id: ControllerId {
                    source,
                    generation: 1,
                },
                kind: ControllerKind::JoyConPair,
            })
        };
        let roster = [
            entry(ControllerSource::GameCube(0)),
            None,
            entry(ControllerSource::BluetoothHidPair(1, 4)),
            None,
        ];
        assert_eq!(roster_light_masks::<6>(&roster), [0, 7, 0, 0, 7, 0]);
        let roster = [
            None,
            entry(ControllerSource::BluetoothHid(1)),
            None,
            entry(ControllerSource::BluetoothHid(4)),
        ];
        assert_eq!(roster_light_masks::<6>(&roster), [0, 3, 0, 0, 15, 0]);
    }
}
