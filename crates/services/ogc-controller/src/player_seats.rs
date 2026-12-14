//! Logical player seats, independent of USB transport and transition slots.
use crate::{ControllerSnapshot, ControllerSource, MAX_CONTROLLERS, MAX_GAMECUBE_CONTROLLERS};

pub(crate) fn assign_players(
    sources: &mut [ControllerSource; MAX_CONTROLLERS],
    snapshot: &mut ControllerSnapshot,
) {
    for source in sources.iter_mut() {
        if *source != ControllerSource::Unknown
            && !snapshot
                .controllers()
                .iter()
                .any(|state| state.source == *source)
        {
            *source = ControllerSource::Unknown;
        }
    }
    for index in 0..snapshot.len() {
        let state = snapshot.controllers()[index];
        if state.source == ControllerSource::Unknown {
            continue;
        }
        let player = sources
            .iter()
            .position(|source| *source == state.source)
            .or_else(|| {
                let free = || {
                    sources
                        .iter()
                        .position(|slot| *slot == ControllerSource::Unknown)
                };
                match state.source {
                    ControllerSource::GameCube(port) | ControllerSource::WiiBluetooth(port) => {
                        let player = usize::from(port);
                        sources
                            .get(player)
                            .is_some_and(|slot| *slot == ControllerSource::Unknown)
                            .then_some(player)
                    }
                    ControllerSource::UsbGameCube { port, .. }
                        if usize::from(port) < MAX_GAMECUBE_CONTROLLERS =>
                    {
                        let player = usize::from(port);
                        if sources[player] == ControllerSource::Unknown {
                            Some(player)
                        } else {
                            free()
                        }
                    }
                    ControllerSource::UsbGameCube { .. } => None,
                    _ => free(),
                }
            });
        if let Some(player) = player {
            sources[player] = state.source;
            snapshot.assign_player(player, state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ControllerState;

    fn sample(
        sources: &mut [ControllerSource; MAX_CONTROLLERS],
        input: &[ControllerSource],
    ) -> ControllerSnapshot {
        let mut snapshot = ControllerSnapshot::empty();
        for source in input {
            let mut state = ControllerState::empty();
            state.source = *source;
            state.connected = true;
            snapshot.push(state);
        }
        assign_players(sources, &mut snapshot);
        snapshot
    }

    #[test]
    fn usb_adapter_transport_slot_does_not_hide_first_player() {
        let mut seats = [ControllerSource::Unknown; MAX_CONTROLLERS];
        let adapter = ControllerSource::UsbGameCube {
            adapter_slot: 1,
            port: 0,
        };
        assert_eq!(
            sample(&mut seats, &[adapter])
                .player(0)
                .map(|state| state.source),
            Some(adapter)
        );
        let other = ControllerSource::UsbGameCube {
            adapter_slot: 2,
            port: 0,
        };
        let next = sample(&mut seats, &[other, adapter]);
        assert_eq!(next.player(0).map(|state| state.source), Some(adapter));
        assert_eq!(next.player(1).map(|state| state.source), Some(other));
    }

    #[test]
    fn new_usb_pad_uses_a_seat_freed_in_the_same_sample() {
        let mut seats = [ControllerSource::Unknown; MAX_CONTROLLERS];
        use ControllerSource::{GameCube, UsbHid};
        sample(
            &mut seats,
            &[UsbHid(0), GameCube(1), GameCube(2), GameCube(3)],
        );
        let changed = sample(
            &mut seats,
            &[GameCube(1), GameCube(2), GameCube(3), UsbHid(1)],
        );
        assert_eq!(changed.player(0).map(|state| state.source), Some(UsbHid(1)));
        for port in 1..=3 {
            assert_eq!(
                changed.player(port).map(|state| state.source),
                Some(GameCube(port as u8))
            );
        }
        assert!(changed.player(4).is_none());
    }

    #[test]
    fn an_existing_seat_is_not_stolen_by_a_late_native_pad() {
        let mut seats = [ControllerSource::Unknown; MAX_CONTROLLERS];
        use ControllerSource::{GameCube, UsbHid};
        sample(&mut seats, &[GameCube(0), UsbHid(0)]);
        let changed = sample(&mut seats, &[GameCube(0), GameCube(1), UsbHid(0)]);
        assert_eq!(changed.player(1).map(|state| state.source), Some(UsbHid(0)));
        assert!(changed.player(2).is_none());
    }
}
