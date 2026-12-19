//! Joy-Con pairing and player-light policy, independent of the Wii radio.
use crate::{Buttons, ControllerKind, ControllerSource, ControllerState, RosterPlayer};

pub(crate) fn single_chord(state: ControllerState) -> bool {
    let rails = Buttons::SL | Buttons::SR;
    state.connected && (state.buttons & rails) == rails
}

pub(crate) fn join_chord(
    states: impl Iterator<Item = (usize, ControllerState)> + Clone,
) -> Option<(usize, usize)> {
    let select = |l, r| {
        let (mut left, mut right) = (None, None);
        for (slot, state) in states
            .clone()
            .filter(|(_, state)| state.connected && !single_chord(*state))
        {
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
    match (
        select(Buttons::L, Buttons::R),
        select(Buttons::ZL, Buttons::ZR),
    ) {
        (Some(first), Some(second)) if first != second => None,
        (a, b) => a.or(b),
    }
}

/// Match live reports by address, never by the previous Bluetooth slots.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PendingPair([[u8; 6]; 2], usize);

impl PendingPair {
    pub(crate) fn new(addresses: [[u8; 6]; 2]) -> Option<Self> {
        crate::JoyConHandoff::new(addresses[0], addresses[1]).map(|pair| Self(pair.0, 0))
    }

    /// One attempt per missing half, then return to general discovery.
    pub(crate) fn page_next(
        &mut self,
        connected: impl Fn([u8; 6]) -> bool,
        mut page: impl FnMut([u8; 6]) -> bool,
    ) -> bool {
        while let Some(&address) = self.0.get(self.1) {
            self.1 += 1;
            if !connected(address) && page(address) {
                return true;
            }
        }
        false
    }

    pub(crate) fn resume(
        pending: &mut Option<Self>,
        states: impl Iterator<Item = (usize, [u8; 6], ControllerState)>,
    ) -> Option<(usize, usize)> {
        let Self(addresses, _) = (*pending)?;
        let mut slots = [None; 2];
        for (slot, address, state) in states.filter(|(_, _, state)| state.connected) {
            let Some(side) = addresses.iter().position(|a| *a == address) else {
                continue;
            };
            let expected = [ControllerKind::JoyConLeft, ControllerKind::JoyConRight];
            if state.kind != expected[side] || slots[side].replace(slot).is_some() {
                return None;
            }
            if single_chord(state) {
                // A surviving half can opt into single play while its partner is away.
                *pending = None;
                return None;
            }
        }
        slots[0].zip(slots[1])
    }
}

pub(crate) fn pair_for_slot(pair: Option<(usize, usize)>, slot: usize) -> Option<(usize, usize)> {
    pair.filter(|&(left, right)| slot == left || slot == right)
}

/// Pick the logical input whose transitions should receive this HID report.
pub(crate) fn route_sample(
    slot: usize,
    state: ControllerState,
    pair: Option<(usize, usize)>,
    combine: impl FnOnce(usize, usize) -> ControllerState,
) -> (usize, ControllerState) {
    if let Some((left, right)) = pair_for_slot(pair, slot) {
        (left, combine(left, right))
    } else {
        (slot, state)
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

    #[test]
    fn page_only_missing_halves_then_allow_discovery() {
        let mut pair = PendingPair::new([[1; 6], [2; 6]]).unwrap();
        assert!(pair.page_next(|a| a == [2; 6], |a| a == [1; 6]));
        assert!(!pair.page_next(|a| a == [2; 6], |_| panic!()));
        assert!(!pair.page_next(|_| false, |_| panic!()));
        let mut pair = PendingPair::new([[1; 6], [2; 6]]).unwrap();
        assert!(pair.page_next(|_| false, |a| a == [2; 6]));
        assert!(!pair.page_next(|_| false, |_| panic!()));
    }

    #[test]
    fn reconnect_tracks_both_halves_across_slot_changes() {
        let mut pending = PendingPair::new([[1; 6], [2; 6]]);
        let left = (
            3,
            [1; 6],
            half(ControllerKind::JoyConLeft, Buttons::empty()),
        );
        let right = (
            0,
            [2; 6],
            half(ControllerKind::JoyConRight, Buttons::empty()),
        );
        let replacement = (0, [3; 6], right.2);
        let wrong_side = (0, right.1, left.2);
        let offline = (
            0,
            right.1,
            ControllerState {
                connected: false,
                ..right.2
            },
        );
        for other in [replacement, wrong_side, offline] {
            assert_eq!(
                PendingPair::resume(&mut pending, [left, other].into_iter()),
                None
            );
        }
        assert_eq!(
            PendingPair::resume(&mut pending, [right, left].into_iter()),
            Some((3, 0))
        );
        assert!(PendingPair::new([[0; 6], [1; 6]]).is_none());
        assert!(PendingPair::new([[1; 6]; 2]).is_none());
    }

    #[test]
    fn single_play_while_disconnected_cancels_rejoin() {
        let mut pending = PendingPair::new([[1; 6], [2; 6]]);
        let left = half(ControllerKind::JoyConLeft, Buttons::SL | Buttons::SR);
        assert_eq!(
            PendingPair::resume(&mut pending, [(1, [1; 6], left)].into_iter()),
            None
        );
        assert!(pending.is_none());
    }

    fn half(kind: ControllerKind, buttons: Buttons) -> ControllerState {
        ControllerState {
            kind,
            buttons,
            connected: true,
            ..ControllerState::empty()
        }
    }

    #[test]
    fn single_grip_requires_both_rails_on_one_connected_half() {
        for kind in [ControllerKind::JoyConLeft, ControllerKind::JoyConRight] {
            assert!(!single_chord(half(kind, Buttons::empty())));
            assert!(!single_chord(half(kind, Buttons::SL)));
            assert!(!single_chord(half(kind, Buttons::SR)));
            let chord = half(kind, Buttons::SL | Buttons::SR);
            assert!(single_chord(chord));
            assert!(!single_chord(ControllerState {
                connected: false,
                ..chord
            }));
        }
    }

    #[test]
    fn joined_halves_share_one_slot_without_swallowing_another_pads_tap() {
        let pair = Some((1, 0));
        let combined = ControllerState {
            source: ControllerSource::BluetoothHidPair(1, 0),
            ..half(ControllerKind::JoyConPair, Buttons::B)
        };
        for slot in [0, 1] {
            let routed = route_sample(slot, ControllerState::empty(), pair, |left, right| {
                assert_eq!((left, right), (1, 0));
                combined
            });
            assert_eq!(routed, (1, combined));
        }

        let mut input = crate::InputTransitions::<3>::new();
        for buttons in [Buttons::empty(), Buttons::A, Buttons::empty()] {
            let pad = ControllerState {
                source: ControllerSource::BluetoothHid(2),
                ..half(ControllerKind::SwitchPro, buttons)
            };
            let (slot, state) = route_sample(2, pad, pair, |_, _| combined);
            input.sample(slot, state).unwrap();
        }
        let pad = input
            .take(2)
            .expect("unrelated controller must keep its own slot");
        assert_eq!(pad.buttons_down, Buttons::A);
        assert_eq!(pad.buttons_up, Buttons::A);
        assert!(pad.buttons.is_empty());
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
            join_chord(
                [
                    (4, half(JoyConLeft, Buttons::ZL)),
                    (1, half(JoyConRight, Buttons::ZR))
                ]
                .into_iter()
            ),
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
