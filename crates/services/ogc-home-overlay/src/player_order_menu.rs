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
}

impl PlayerOrderMenu {
    pub fn is_open(&self) -> bool {
        self.dashboard.is_ordering()
    }

    /// Committed roster, never the in-progress order.
    pub fn slots(&self) -> &[Option<RosterPlayer>; 4] {
        self.dashboard.slots()
    }

    /// Returns true when gameplay must pause. This includes the frame that
    /// closed the editor and subsequent frames with buttons still held.
    /// Use is_open, not this return value, to decide whether to draw.
    pub fn update(&mut self, snapshot: &ControllerSnapshot) -> bool {
        let live = snapshot.controllers().iter().filter(|pad| pad.connected);
        if self.waiting_for_release {
            self.waiting_for_release = live.clone().any(|pad| {
                let axes = pad.axes;
                !(pad.buttons | pad.buttons_down | pad.buttons_up).is_empty()
                    || [axes.left_x, axes.left_y, axes.right_x, axes.right_y]
                        .into_iter()
                        .any(|axis| axis.unsigned_abs() >= 8192)
            });
            if self.waiting_for_release {
                return true;
            }
        }
        // The dashboard owns presence and chord collection. No automatic
        // opening, discovery, Find, or other system operations in this editor.
        self.dashboard.update(snapshot, false, false, false);
        let action = PlayerOrderAction::from_keys(live.flat_map(keys), false);
        if self.is_open() {
            if action != PlayerOrderAction::Stay {
                self.dashboard
                    .finish_player_order(action == PlayerOrderAction::Apply, snapshot);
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
