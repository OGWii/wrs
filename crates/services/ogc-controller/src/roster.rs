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
    automatic_bluetooth: bool,
}

impl ControllerRoster {
    /// Auto-assign connected native Wii Remotes after reserving GameCube ports.
    pub const fn with_automatic_wii_remotes() -> Self {
        Self {
            slots: [None; 4],
            automatic_wii_remotes: true,
            automatic_joycons: false,
            automatic_bluetooth: false,
        }
    }

    /// Automatically seat Joy-Cons, preserving GameCube and native Wii Remote priority.
    pub const fn with_automatic_joycons(mut self) -> Self {
        self.automatic_joycons = true;
        self
    }

    /// Seat any ready Bluetooth controller without requiring a join chord.
    pub fn with_automatic_bluetooth() -> Self {
        Self {
            automatic_bluetooth: true,
            ..Self::default()
        }
    }

    /// Reserve connected USB pads in their manager-assigned positions. Use this
    /// before presence or chord collection in both rosters of a direct editor.
    /// USB slot numbers are transport indices, not logical player numbers.
    pub fn reserve_assigned_usb(&mut self, snapshot: &crate::ControllerSnapshot) {
        let mut displaced = [None; 4];
        for (index, seat) in self.slots.iter_mut().enumerate() {
            let usb = snapshot.player(index).and_then(|pad| {
                if !pad.connected || !is_usb(pad.source) {
                    return None;
                }
                let id = snapshot.controller_id(pad.source)?;
                let kind = snapshot.connected_state(id)?.kind;
                Some(RosterPlayer { id, kind })
            });
            if usb.is_some() || seat.is_some_and(|p| is_usb(p.id.source)) {
                displaced[index] = seat.filter(|p| is_bluetooth(p.id.source));
                *seat = usb;
            }
        }
        // A USB hotplug need not erase a previously collected wireless chord.
        for player in displaced.into_iter().flatten() {
            self.admit(player.id, player.kind);
        }
    }

    /// Start a provisional order without changing the active roster.
    pub fn begin_bluetooth_order(&self) -> Self {
        Self {
            slots: self
                .slots
                .map(|slot| slot.filter(|p| !is_bluetooth(p.id.source))),
            ..Self::default()
        }
    }

    /// Add Bluetooth players in chord order. A held chord without a new edge
    /// cannot claim a slot. A disconnected identity cannot keep its claim.
    pub fn collect_bluetooth_order(
        &mut self,
        controllers: impl Iterator<Item = (ControllerId, ControllerState)> + Clone,
    ) {
        self.sync_presence(controllers.clone());
        for (id, state) in controllers {
            if state.connected && is_bluetooth(id.source) && joins(state) {
                self.admit(id, state.kind);
            }
        }
    }

    /// Apply a freshly sampled order. Controllers not selected by a chord
    /// take the remaining slots in their previous relative order.
    pub fn apply_bluetooth_order(&mut self, order: Self) {
        self.try_apply_bluetooth_order(order);
    }

    /// Return true only if at least one Bluetooth selection was committed.
    pub fn try_apply_bluetooth_order(&mut self, order: Self) -> bool {
        let mut next = self.begin_bluetooth_order();
        // A disconnect can leave a hole before a live selection. Preserve
        // the previewed number, never replacing an active wired reservation.
        let mut committed = false;
        for (seat, choice) in next.slots.iter_mut().zip(order.slots) {
            if seat.is_none() && choice.is_some_and(|p| is_bluetooth(p.id.source)) {
                *seat = choice;
                committed = true;
            }
        }
        if !committed {
            return false;
        }
        for p in self.slots.into_iter().flatten() {
            if is_bluetooth(p.id.source) {
                next.admit(p.id, p.kind);
            }
        }
        self.slots = next.slots;
        true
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
            if let Some(player) = slot {
                *slot = controllers
                    .clone()
                    .find(|(id, state)| *id == player.id && state.connected)
                    .map(|(id, state)| RosterPlayer {
                        id,
                        kind: state.kind,
                    });
            }
        }
        for (id, state) in controllers.clone() {
            if let ControllerSource::GameCube(port) = id.source
                && state.connected
                && let Some(slot) = self.slots.get_mut(usize::from(port))
                && !slot.is_some_and(|p| is_usb(p.id.source))
            {
                *slot = Some(RosterPlayer {
                    id,
                    kind: state.kind,
                });
            }
        }
        if self.automatic_wii_remotes && self.automatic_joycons && !self.automatic_bluetooth {
            for (id, state) in controllers.clone() {
                if state.connected && is_native_remote(id, state) {
                    self.admit(id, state.kind);
                }
            }
        }
        for (id, state) in controllers {
            if state.connected && self.auto_seats(id, state) {
                self.admit(id, state.kind);
            }
        }
    }

    fn auto_seats(&self, id: ControllerId, state: ControllerState) -> bool {
        (self.automatic_bluetooth && is_bluetooth(id.source))
            || (self.automatic_wii_remotes && is_native_remote(id, state))
            || (self.automatic_joycons && is_joycon(id, state))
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
            let auto_seated = self.auto_seats(id, state);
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
                        || is_usb(id.source)
                        || auto_seated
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

fn is_usb(source: ControllerSource) -> bool {
    matches!(
        source,
        ControllerSource::UsbHid(_) | ControllerSource::UsbGameCube { .. }
    )
}

fn is_bluetooth(source: ControllerSource) -> bool {
    matches!(
        source,
        ControllerSource::WiiBluetooth(_)
            | ControllerSource::BluetoothHid(_)
            | ControllerSource::BluetoothHidPair(_, _)
    )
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
        (
            ControllerSource::BluetoothHid(_),
            ControllerKind::JoyConLeft | ControllerKind::JoyConRight
        ) | (
            ControllerSource::BluetoothHidPair(_, _),
            ControllerKind::JoyConPair
        )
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
    fn back_keeps_the_reserved_usb_player_seated() {
        let (id, pad) = input(ControllerSource::UsbHid(3), 2, Buttons::B, Buttons::B);
        let mut snapshot = crate::ControllerSnapshot::empty();
        snapshot.push_identified(pad, id);
        snapshot.assign_player(1, pad);
        let mut roster = ControllerRoster::with_automatic_bluetooth();
        roster.reserve_assigned_usb(&snapshot);
        assert_eq!(roster.update([(id, pad)].into_iter()), RosterAction::Back);
        assert_eq!(roster.slots()[1].unwrap().id, id);
    }

    #[test]
    fn direct_order_reserves_assigned_usb_ports_before_bluetooth_and_drops_unassigned() {
        let gc = input(
            ControllerSource::GameCube(1),
            1,
            Buttons::empty(),
            Buttons::empty(),
        );
        let remote = input(
            ControllerSource::WiiBluetooth(0),
            2,
            Buttons::empty(),
            Buttons::empty(),
        );
        let usb = input(
            ControllerSource::UsbHid(3),
            3,
            Buttons::empty(),
            Buttons::empty(),
        );
        let adapter = input(
            ControllerSource::UsbGameCube {
                adapter_slot: 0,
                port: 2,
            },
            4,
            Buttons::empty(),
            Buttons::empty(),
        );
        let mut snapshot = crate::ControllerSnapshot::empty();
        let live = [gc, remote, usb, adapter];
        for (id, state) in live {
            snapshot.push_identified(state, id);
        }
        snapshot.assign_player(0, usb.1);
        snapshot.assign_player(2, adapter.1);
        let mut roster = ControllerRoster::with_automatic_bluetooth();
        roster.reserve_assigned_usb(&snapshot);
        roster.sync_presence(live.into_iter());
        assert_eq!(
            roster.slots().map(|p| p.map(|p| p.id)),
            [Some(usb.0), Some(gc.0), Some(adapter.0), Some(remote.0)]
        );
        let order = roster.begin_bluetooth_order();
        assert_eq!(
            order.slots().map(|p| p.map(|p| p.id)),
            [Some(usb.0), Some(gc.0), Some(adapter.0), None]
        );
        // A source can remain connected while losing its player assignment.
        roster.reserve_assigned_usb(&crate::ControllerSnapshot::empty());
        roster.sync_presence(live.into_iter());
        assert!(roster.slots()[0].is_none() && roster.slots()[2].is_none());
    }

    #[test]
    fn direct_order_tracks_usb_replacement_and_does_not_duplicate_a_moved_slot() {
        let mut roster = ControllerRoster::with_automatic_bluetooth();
        for (generation, slot) in [(1, 0), (2, 0), (2, 3)] {
            let usb = input(
                ControllerSource::UsbHid(1),
                generation,
                Buttons::empty(),
                Buttons::empty(),
            );
            let mut snapshot = crate::ControllerSnapshot::empty();
            snapshot.push_identified(usb.1, usb.0);
            snapshot.assign_player(slot, usb.1);
            roster.reserve_assigned_usb(&snapshot);
            roster.sync_presence([usb].into_iter());
            assert_eq!(roster.slots()[slot].unwrap().id, usb.0);
            assert_eq!(roster.slots().iter().flatten().count(), 1);
        }
    }

    #[test]
    fn apply_keeps_a_selected_player_beside_an_assigned_usb_pad_after_disconnect() {
        let idle = Buttons::empty();
        let chord = Buttons::X | Buttons::Y;
        let mut usb = input(ControllerSource::UsbHid(3), 1, idle, idle);
        usb.1.kind = ControllerKind::GenericUsbHid;
        let first = input(ControllerSource::WiiBluetooth(0), 1, chord, chord);
        let second = input(ControllerSource::WiiBluetooth(1), 1, chord, chord);
        let mut snapshot = crate::ControllerSnapshot::empty();
        snapshot.push_identified(usb.1, usb.0);
        snapshot.assign_player(1, usb.1);
        let mut roster = ControllerRoster::with_automatic_bluetooth();
        roster.reserve_assigned_usb(&snapshot);
        roster.sync_presence([first, second, usb].into_iter());
        let mut order = roster.begin_bluetooth_order();
        order.collect_bluetooth_order([first, second, usb].into_iter());
        let live = [input(second.0.source, 1, idle, idle), usb];
        roster.sync_presence(live.into_iter());
        order.collect_bluetooth_order(live.into_iter());
        let preview = *order.slots();
        assert_eq!(
            preview.map(|p| p.map(|p| p.id)),
            [None, Some(usb.0), Some(second.0), None]
        );
        assert!(roster.try_apply_bluetooth_order(order));
        assert_eq!(roster.slots(), &preview);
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
        let left = joy(
            ControllerSource::BluetoothHid(0),
            ControllerKind::JoyConLeft,
        );
        let right = joy(
            ControllerSource::BluetoothHid(1),
            ControllerKind::JoyConRight,
        );
        roster.sync_presence([wired, left, right].into_iter());
        assert_eq!(
            roster.slots().map(|s| s.map(|p| p.id)),
            [Some(wired.0), Some(left.0), Some(right.0), None]
        );
        let pair = joy(
            ControllerSource::BluetoothHidPair(0, 1),
            ControllerKind::JoyConPair,
        );
        roster.sync_presence([wired, pair].into_iter());
        assert_eq!(
            roster.slots().map(|s| s.map(|p| p.id)),
            [Some(wired.0), Some(pair.0), None, None]
        );
        let full = (0..4).map(|port| input(ControllerSource::GameCube(port), 1, no, no));
        roster.sync_presence(full.chain([pair]));
        for (port, slot) in roster.slots().iter().enumerate() {
            assert_eq!(
                slot.unwrap().id.source,
                ControllerSource::GameCube(port as u8)
            );
        }
    }

    #[test]
    fn bluetooth_order_uses_new_chords_and_preserves_unselected_players() {
        let mut roster = ControllerRoster::with_automatic_bluetooth();
        let no = Buttons::empty();
        let remote_chord = Buttons::X | Buttons::Y;
        let pad_chord = Buttons::L | Buttons::R;
        let wired = input(ControllerSource::GameCube(1), 1, no, no);
        let remote = input(
            ControllerSource::WiiBluetooth(3),
            1,
            remote_chord,
            Buttons::Y,
        );
        let pad = |generation, down| {
            let (id, state) = input(
                ControllerSource::BluetoothHid(2),
                generation,
                pad_chord,
                down,
            );
            (
                id,
                ControllerState {
                    kind: ControllerKind::SwitchPro,
                    ..state
                },
            )
        };
        let idle_pad = pad(1, no);
        let third = input(ControllerSource::WiiBluetooth(0), 1, no, no);
        let ids = |roster: &ControllerRoster| roster.slots().map(|p| p.map(|p| p.id));
        roster.sync_presence([remote, wired, idle_pad, third].into_iter());
        let mut order = roster.begin_bluetooth_order();
        order.collect_bluetooth_order([wired, idle_pad, third].into_iter());
        assert_eq!(ids(&order), [None, Some(wired.0), None, None]);

        let pressed = pad(1, Buttons::R);
        order.collect_bluetooth_order([wired, pressed, third].into_iter());
        order.collect_bluetooth_order([remote, wired, idle_pad, third].into_iter());
        assert_eq!(
            ids(&order),
            [Some(pressed.0), Some(wired.0), Some(remote.0), None]
        );
        assert_eq!(
            ids(&roster),
            [
                Some(remote.0),
                Some(wired.0),
                Some(pressed.0),
                Some(third.0)
            ]
        );

        let replacement = pad(2, no);
        let live = [remote, wired, replacement, third];
        roster.sync_presence(live.into_iter());
        order.collect_bluetooth_order(
            live.map(|(id, mut state)| {
                state.buttons_down = no;
                (id, state)
            })
            .into_iter(),
        );
        assert_eq!(ids(&order), [None, Some(wired.0), Some(remote.0), None]);
        let selected = pad(2, Buttons::R);
        order.collect_bluetooth_order([remote, wired, selected, third].into_iter());
        roster.apply_bluetooth_order(order);
        assert_eq!(
            ids(&roster),
            [
                Some(selected.0),
                Some(wired.0),
                Some(remote.0),
                Some(third.0)
            ]
        );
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
