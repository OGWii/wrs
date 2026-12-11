//! App-owned shortcut to the shared Change Player Order editor.
use crate::{
    Key,
    controller_dashboard::{ControllerDashboard, HomeRosterFocus, PlayerOrderAction},
    controller_render::draw_controller_roster_panel,
    joycon_menu::JoyConMenuProfile,
    menu_canvas::MenuCanvas,
};
use ogc_controller::{Buttons, ControllerKind, ControllerSnapshot, ControllerState, RosterPlayer};

/// One instance per application. It does not poll devices, initiate pairing,
/// or map gameplay. Feed it the same snapshot as the rest of the frame.
#[derive(Default)]
pub struct PlayerOrderMenu {
    dashboard: ControllerDashboard,
    waiting_for_release: bool,
    applied: bool,
}

impl PlayerOrderMenu {
    pub fn is_open(&self) -> bool {
        self.dashboard.is_ordering()
    }

    /// Committed roster, never the in-progress order.
    pub fn slots(&self) -> &[Option<RosterPlayer>; 4] {
        self.dashboard.slots()
    }

    /// Present only on the update that confirmed a live Bluetooth selection.
    /// Copy it in that frame. Cancel, empty Apply and hotplug are not commits.
    pub fn applied_order(&self) -> Option<&[Option<RosterPlayer>; 4]> {
        self.applied.then(|| self.slots())
    }

    /// Returns true when gameplay must pause. This includes the frame that
    /// closed the editor and subsequent frames with buttons still held.
    /// Use is_open, not this return value, to decide whether to draw.
    pub fn update(&mut self, snapshot: &ControllerSnapshot) -> bool {
        self.applied = false;
        let live = snapshot.controllers().iter().filter(|pad| pad.connected);
        if self.waiting_for_release {
            self.waiting_for_release = release_blocked(
                snapshot.controllers(),
                snapshot.resets(),
                snapshot.errors().next().is_some(),
            );
        }
        // The dashboard owns presence and chord collection. No automatic
        // opening, discovery, Find, or other system operations in this editor.
        self.dashboard
            .update_direct_order(snapshot, self.waiting_for_release);
        if self.waiting_for_release {
            return true;
        }
        let action = PlayerOrderAction::from_keys(live.flat_map(keys), false);
        if self.is_open() {
            if action != PlayerOrderAction::Stay {
                self.applied = self
                    .dashboard
                    .commit_order(action == PlayerOrderAction::Apply, snapshot);
                self.dashboard.close_panel();
                self.waiting_for_release = true;
            }
            return true;
        }
        if action == PlayerOrderAction::CloseHome {
            self.dashboard.open_panel();
            self.dashboard.start_player_order();
            self.waiting_for_release = true;
            return true;
        }
        false
    }

    pub fn draw(&self, canvas: &mut impl MenuCanvas) {
        if self.is_open() {
            draw_controller_roster_panel(
                canvas,
                &self.dashboard,
                HomeRosterFocus::ChangeOrder,
                None,
            );
        }
    }
}

// Disconnects can carry a quick tap even after the source has left the
// connected list. A failed poll with no live samples isn't neutral either.
fn release_blocked<'a>(
    pads: &[ControllerState],
    mut resets: impl Iterator<Item = &'a ogc_controller::ControllerReset>,
    failed: bool,
) -> bool {
    if resets.any(|reset| !(reset.state.buttons_down | reset.state.buttons_up).is_empty()) {
        return true;
    }
    let mut sampled = false;
    for pad in pads.iter().filter(|pad| pad.connected) {
        sampled = true;
        let axes = pad.axes;
        if !(pad.buttons | pad.buttons_down | pad.buttons_up).is_empty()
            || [axes.left_x, axes.left_y, axes.right_x, axes.right_y]
                .into_iter()
                .any(|axis| axis.unsigned_abs() >= 8192)
        {
            return true;
        }
    }
    failed && !sampled
}

fn keys(pad: &ControllerState) -> impl Iterator<Item = Key> {
    let down = pad.buttons_down;
    let grip = JoyConMenuProfile::for_kind(pad.kind);
    // Check both held buttons and the new edge on this same physical pad.
    let chord = match pad.kind {
        ControllerKind::GameCube => Buttons::START | Buttons::Z,
        ControllerKind::GenericUsbHid
        | ControllerKind::GenericBluetoothHid
        | ControllerKind::XboxOne => Buttons::START | Buttons::SELECT,
        _ => Buttons::empty(),
    };
    let home = down.contains(Buttons::HOME)
        || (!chord.is_empty() && (pad.buttons & chord) == chord && !(down & chord).is_empty());
    grip.into_iter()
        .flat_map(move |profile| profile.keys(down))
        .chain(
            [
                (home, Key::Home),
                (down.contains(Buttons::A), Key::Confirm),
                (down.contains(Buttons::B), Key::Back),
            ]
            .into_iter()
            .filter_map(move |(pressed, key)| (grip.is_none() && pressed).then_some(key)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ogc_controller::{ControllerSource, InputTransitions, ResetReason};

    #[test]
    fn release_gate_consumes_unplug_edges_and_unsampled_errors() {
        let pad = ControllerState {
            source: ControllerSource::BluetoothHid(0),
            connected: true,
            ..ControllerState::empty()
        };
        let mut input = InputTransitions::<1>::new();
        input.sample(0, pad).unwrap();
        input.take(0).unwrap();
        input
            .sample(
                0,
                ControllerState {
                    buttons: Buttons::A,
                    ..pad
                },
            )
            .unwrap();
        input.reset(0, ResetReason::Disconnected).unwrap();
        let reset = input.take_reset(0).unwrap();
        assert!(release_blocked(&[pad], [&reset].into_iter(), false));
        assert!(release_blocked(&[], core::iter::empty(), true));
        assert!(!release_blocked(&[pad], core::iter::empty(), true));
        assert!(!release_blocked(&[], core::iter::empty(), false));
    }
}
