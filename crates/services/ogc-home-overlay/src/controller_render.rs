//! Controller dashboard layout and original controller silhouettes.

use ogc_controller::{
    Buttons, ControllerCapabilities, ControllerColors, ControllerConnection, ControllerKind,
    ControllerSnapshot, ControllerSource, RosterPlayer,
};

use crate::controller_dashboard::{
    CalibrationStatus, ControllerDashboard, HomeRosterFocus, LiveControllerTest, LiveTestAction,
    RemoteDetailsAction, RemoteSession, WiiRemoteDetails, has_locator, wii_remote_channel,
};
use crate::menu_canvas::{Color, MenuCanvas, Rect, draw_home_focus_glow, draw_home_gradient, rect};

use crate::SCAN_BLUETOOTH_LABEL;

const WHITE: Color = Color::rgb(249, 253, 255);
const INK: Color = Color::rgb(17, 46, 66);
const BLUE: Color = Color::rgb(9, 91, 137);
const MUTED: Color = Color::rgb(60, 87, 107);
const PALE: Color = Color::rgb(230, 241, 247);
const BORDER: Color = Color::rgb(133, 162, 179);
const NAVY: Color = Color::rgb(8, 28, 45);
const KEY: Color = Color::rgb(27, 63, 85);
const ROSTER_MUTED: Color = Color::rgb(163, 191, 208);
const ROSTER_DISABLED: Color = Color::rgb(117, 135, 147);
const PANEL_GRADIENT: [Color; 4] = [
    Color::rgb(31, 70, 92),
    Color::rgb(19, 39, 51),
    Color::rgb(4, 10, 15),
    Color::rgb(18, 41, 55),
];
const PANEL_WIDTH: f32 = 572.0;
const PANEL_TOP: f32 = 55.0;
const PADDING: f32 = 12.0;
const GAP: f32 = 12.0;
const COLUMN: f32 = (PANEL_WIDTH - 2.0 * PADDING - GAP) / 2.0;
const CARD_Y: f32 = 37.0;
const CARD_HEIGHT: f32 = 64.0;
const CARD_INSET: f32 = 5.0;
const CARD_STEP: f32 = CARD_HEIGHT + 8.0;
const CARD_BUTTON_WIDTH: f32 = 49.0;
const CARD_BUTTON_HEIGHT: f32 = 24.0;
const CARD_DEVICE_Y: f32 = 38.0;
const CARD_COLOR_HEIGHT: f32 = 6.0;
const CARD_LABEL_INSET: f32 = 10.0;
const DIVIDER_Y: f32 = CARD_Y + CARD_STEP + CARD_HEIGHT + 9.0;
const ACTION_Y: f32 = DIVIDER_Y + 14.0;
const HELP_Y: f32 = ACTION_Y + 36.0;
const STATUS_Y: f32 = 252.0;
const BACK_Y: f32 = 278.0;
const PANEL_HEIGHT: f32 = 305.0;

fn panel_left(width: u16) -> f32 {
    ((f32::from(width) - PANEL_WIDTH) / 2.0).max(0.0)
}

fn controller_card_bounds(width: u16, index: u8) -> Rect {
    rect(
        panel_left(width) + PADDING + f32::from(index % 2) * (COLUMN + GAP),
        PANEL_TOP + CARD_Y + f32::from(index / 2) * CARD_STEP,
        COLUMN,
        CARD_HEIGHT,
    )
}

pub fn home_roster_button_bounds(width: u16, page: HomeRosterFocus) -> Rect {
    let left = panel_left(width) + PADDING;
    match page {
        HomeRosterFocus::Find(index)
        | HomeRosterFocus::Test(index)
        | HomeRosterFocus::More(index) => {
            let card = controller_card_bounds(width, index);
            let end = card.right() - CARD_INSET;
            let from_right = match page {
                HomeRosterFocus::Find(_) => 2.0,
                HomeRosterFocus::Test(_) => 1.0,
                _ => 0.0,
            };
            let button_offset = from_right * (CARD_BUTTON_WIDTH + CARD_INSET);
            rect(
                end - CARD_BUTTON_WIDTH - button_offset,
                card.y + 8.0,
                CARD_BUTTON_WIDTH,
                CARD_BUTTON_HEIGHT,
            )
        }
        HomeRosterFocus::Scan => rect(left, PANEL_TOP + ACTION_Y, 152.0, 29.0),
        HomeRosterFocus::ChangeOrder => rect(left + 152.0 + GAP, PANEL_TOP + ACTION_Y, 152.0, 29.0),
        HomeRosterFocus::WirelessSettings => rect(
            left + 2.0 * (152.0 + GAP),
            PANEL_TOP + ACTION_Y,
            PANEL_WIDTH - 2.0 * PADDING - 2.0 * (152.0 + GAP),
            29.0,
        ),
    }
}

pub fn home_roster_button_at(width: u16, x: f32, y: f32) -> Option<HomeRosterFocus> {
    HomeRosterFocus::buttons().find(|&button| {
        let rect = home_roster_button_bounds(width, button);
        (rect.x..rect.right()).contains(&x) && (rect.y..rect.bottom()).contains(&y)
    })
}

/// Check only the visible Apply button while the order editor is open.
pub fn player_order_apply_at(width: u16, x: f32, y: f32) -> bool {
    home_roster_button_at(width, x, y) == Some(HomeRosterFocus::ChangeOrder)
}

/// Draw controller assignment and setup together over the HOME backdrop.
pub fn draw_controller_roster_panel(
    frame: &mut impl MenuCanvas,
    dashboard: &ControllerDashboard,
    focus: HomeRosterFocus,
    status: Option<&str>,
) {
    let x = panel_left(frame.logical_width());
    let y = PANEL_TOP;
    let left_column = x + PADDING;
    let right_column = left_column + COLUMN + GAP;
    draw_home_gradient(frame, rect(x, y, PANEL_WIDTH, PANEL_HEIGHT), PANEL_GRADIENT);
    let ordering = dashboard.is_ordering();
    let title = if ordering {
        "Change Player Order"
    } else {
        "Controllers"
    };
    label(frame, left_column, y + 6.0, title, 1.5, WHITE);
    let diagnostic = if cfg!(feature = "native-radio-diagnostics") {
        Some("BT radio probe + Net")
    } else if cfg!(feature = "joycon-reconnect-probe") {
        Some("BT reconnect probe")
    } else {
        None
    };
    if let Some(diagnostic) = diagnostic {
        label(frame, right_column, y + 7.0, diagnostic, 0.85, ROSTER_MUTED);
    }

    for (index, slot) in dashboard.display_slots().iter().enumerate() {
        let card = controller_card_bounds(frame.logical_width(), index as u8);
        let (left, top) = (card.x, card.y);
        let connected = slot.is_some();
        draw_home_gradient(
            frame,
            card,
            if connected {
                [
                    Color {
                        red: 83,
                        green: 121,
                        blue: 143,
                        alpha: 245,
                    },
                    Color {
                        red: 58,
                        green: 94,
                        blue: 115,
                        alpha: 245,
                    },
                    Color {
                        red: 42,
                        green: 73,
                        blue: 91,
                        alpha: 245,
                    },
                    Color {
                        red: 71,
                        green: 105,
                        blue: 124,
                        alpha: 245,
                    },
                ]
            } else {
                [
                    Color {
                        red: 88,
                        green: 111,
                        blue: 125,
                        alpha: 190,
                    },
                    Color {
                        red: 64,
                        green: 85,
                        blue: 99,
                        alpha: 190,
                    },
                    Color {
                        red: 43,
                        green: 62,
                        blue: 75,
                        alpha: 190,
                    },
                    Color {
                        red: 72,
                        green: 94,
                        blue: 108,
                        alpha: 190,
                    },
                ]
            },
        );
        draw_home_gradient(
            frame,
            rect(left + 1.0, top + 1.0, COLUMN - 2.0, CARD_HEIGHT - 2.0),
            if connected {
                [
                    Color {
                        red: 0,
                        green: 5,
                        blue: 10,
                        alpha: 200,
                    },
                    Color {
                        red: 0,
                        green: 4,
                        blue: 8,
                        alpha: 205,
                    },
                    Color {
                        red: 0,
                        green: 3,
                        blue: 7,
                        alpha: 210,
                    },
                    Color {
                        red: 0,
                        green: 5,
                        blue: 10,
                        alpha: 205,
                    },
                ]
            } else {
                [
                    Color {
                        red: 0,
                        green: 5,
                        blue: 10,
                        alpha: 135,
                    },
                    Color {
                        red: 0,
                        green: 4,
                        blue: 8,
                        alpha: 140,
                    },
                    Color {
                        red: 0,
                        green: 3,
                        blue: 7,
                        alpha: 145,
                    },
                    Color {
                        red: 0,
                        green: 5,
                        blue: 10,
                        alpha: 140,
                    },
                ]
            },
        );
        let player = ["Player 1", "Player 2", "Player 3", "Player 4"][index];
        label(
            frame,
            left + CARD_LABEL_INSET,
            top + 11.0,
            player,
            1.0,
            ROSTER_MUTED,
        );
        let name = slot.map_or_else(
            || {
                if ordering {
                    "Open slot"
                } else {
                    "Not connected"
                }
                .into()
            },
            |player| {
                let name = device_art(player.kind).0;
                let link =
                    connection_label(dashboard.display_connections()[index], player.id.source);
                alloc::format!("{name} ({link})")
            },
        );
        label(
            frame,
            left + CARD_LABEL_INSET,
            top + CARD_DEVICE_Y,
            &name,
            0.87,
            if connected { WHITE } else { ROSTER_MUTED },
        );
        if let Some(player) = slot {
            draw_controller_colors(frame, card, player.kind, dashboard.display_colors(index));
        }
        if ordering {
            continue;
        }
        let find_enabled =
            slot.is_some_and(|player| has_locator(player, dashboard.connections()[index]));
        let test_enabled = connected;
        for (target, value, enabled) in [
            (HomeRosterFocus::Find(index as u8), "Find", find_enabled),
            (HomeRosterFocus::Test(index as u8), "Test", test_enabled),
            (
                HomeRosterFocus::More(index as u8),
                "More",
                slot.and_then(wii_remote_channel).is_some(),
            ),
        ] {
            home_roster_button(
                frame,
                home_roster_button_bounds(frame.logical_width(), target),
                value,
                focus == target,
                enabled,
            );
        }
    }
    frame.fill(
        rect(left_column, y + DIVIDER_Y, COLUMN * 2.0 + GAP, 1.0),
        KEY,
    );
    if ordering {
        home_roster_button(
            frame,
            home_roster_button_bounds(frame.logical_width(), HomeRosterFocus::ChangeOrder),
            "Apply Order",
            true,
            true,
        );
        label(
            frame,
            left_column,
            y + HELP_Y,
            "Press in player order: L + R, Joy-Con SL + SR, or Wii Remote 1 + 2.",
            0.85,
            ROSTER_MUTED,
        );
        label(
            frame,
            left_column,
            y + BACK_Y,
            "Press Confirm to apply or Back to cancel.",
            1.0,
            ROSTER_MUTED,
        );
        return;
    }
    #[cfg(not(feature = "native-radio-diagnostics"))]
    let help = if cfg!(feature = "joycon-reconnect-probe") {
        alloc::format!(
            "Joy-Con: {} verified, {} provisional",
            dashboard.joycon_session_bonds(),
            dashboard.joycon_provisional_keys()
        )
    } else {
        alloc::string::String::from(
            "Press a button to wake a paired controller. Scan to pair a new one.",
        )
    };
    #[cfg(feature = "native-radio-diagnostics")]
    let help = {
        let trace = dashboard.radio_trace;
        alloc::format!(
            "BT attempts {}  Ready {}  Key match/miss {}/{}  Auth {}",
            trace.connection_attempts,
            trace.ready_connections,
            trace.link_key_matches,
            trace.link_key_misses,
            trace
                .last_authentication_status
                .map_or_else(|| "-".into(), |s| alloc::format!("{s:02X}")),
        )
    };
    label(frame, left_column, y + HELP_Y, &help, 0.85, ROSTER_MUTED);
    for (target, value, enabled) in [
        (
            HomeRosterFocus::Scan,
            SCAN_BLUETOOTH_LABEL,
            !dashboard.is_full(),
        ),
        (HomeRosterFocus::ChangeOrder, "Change Order", true),
        (
            HomeRosterFocus::WirelessSettings,
            "Wireless Controller Settings",
            true,
        ),
    ] {
        home_roster_button(
            frame,
            home_roster_button_bounds(frame.logical_width(), target),
            value,
            focus == target,
            enabled,
        );
    }
    let status = if dashboard.is_full() {
        dashboard.status()
    } else {
        status.or_else(|| dashboard.status())
    };
    if let Some(status) = status {
        label(frame, left_column, y + STATUS_Y, status, 1.0, PALE);
    }
    let back_hint = "Press B or HOME to go back.";
    #[cfg(feature = "native-radio-diagnostics")]
    let trace_hint = dashboard.radio_trace.input_channel_failure.map(|t| {
        alloc::format!(
            "HID #{}  peers {}  {} auth {}  C {:02X} I {:02X}  ACL {}/{}",
            t.sequence,
            t.ready_peers,
            if t.incoming { "in" } else { "out" },
            u8::from(t.authenticated),
            t.control,
            t.interrupt,
            t.outstanding_acl,
            t.adapter_credits,
        )
    });
    #[cfg(feature = "native-radio-diagnostics")]
    let back_hint = trace_hint.as_deref().unwrap_or(back_hint);
    label(frame, left_column, y + BACK_Y, back_hint, 1.0, ROSTER_MUTED);
}

fn home_roster_button(
    frame: &mut impl MenuCanvas,
    bounds: Rect,
    value: &str,
    focused: bool,
    enabled: bool,
) {
    let shades = if focused {
        draw_home_focus_glow(frame, bounds);
        if enabled {
            [138, 104, 85, 64]
        } else {
            [62, 53, 45, 37]
        }
    } else if enabled {
        [74, 54, 38, 26]
    } else {
        [42, 34, 28, 22]
    };
    draw_home_gradient(frame, bounds, shades.map(|s| Color::rgb(s, s, s)));
    centered(
        frame,
        bounds.x + bounds.width / 2.0,
        bounds.y + (bounds.height - 15.0) / 2.0,
        value,
        1.0,
        if !enabled {
            ROSTER_DISABLED
        } else if focused {
            WHITE
        } else {
            ROSTER_MUTED
        },
    );
}

fn wireless_row_bounds(width: u16, index: usize) -> Rect {
    let x = (f32::from(width) - 416.0) * 0.5 + 14.0;
    rect(x, 108.0 + 31.0 * index as f32, 388.0, 27.0)
}

fn wireless_control_bounds(width: u16, index: usize, row: crate::wireless_settings::Row) -> Rect {
    let bounds = wireless_row_bounds(width, index);
    if row == crate::wireless_settings::Row::Sideways {
        // The label is not a button. The right half contains the switch.
        let half = (bounds.width - 10.0) * 0.5;
        return rect(bounds.right() - half, bounds.y, half, bounds.height);
    }
    bounds
}

fn hits(bounds: Rect, x: f32, y: f32) -> bool {
    (bounds.x..bounds.right()).contains(&x) && (bounds.y..bounds.bottom()).contains(&y)
}

pub fn wireless_settings_row_at(width: u16, count: usize, x: f32, y: f32) -> Option<usize> {
    (0..count).find(|&i| hits(wireless_row_bounds(width, i), x, y))
}

/// Use the same rows for feature-aware painting, hit testing and menu input.
pub fn wireless_settings_row_at_for(
    width: u16,
    rows: &[crate::wireless_settings::Row],
    x: f32,
    y: f32,
) -> Option<usize> {
    rows.iter()
        .enumerate()
        .position(|(i, &row)| hits(wireless_control_bounds(width, i, row), x, y))
}

pub fn draw_wireless_settings(
    frame: &mut impl MenuCanvas,
    menu: crate::wireless_settings::Menu,
    idle_seconds: u32,
    rumble: bool,
    reconnecting: bool,
    notice: Option<&str>,
) {
    draw_wireless_settings_with_sideways(
        frame,
        menu,
        idle_seconds,
        rumble,
        reconnecting,
        notice,
        None,
    );
}

/// Draw the optional sideways switch from the host's current setting.
pub fn draw_wireless_settings_with_sideways(
    frame: &mut impl MenuCanvas,
    menu: crate::wireless_settings::Menu,
    idle_seconds: u32,
    rumble: bool,
    reconnecting: bool,
    notice: Option<&str>,
    sideways: Option<bool>,
) {
    use crate::wireless_settings::{Family, Row, idle_label};
    let x = (f32::from(frame.logical_width()) - 416.0) * 0.5;
    let rows = menu.rows_with_sideways(sideways.is_some());
    let height = 72.0 + rows.len() as f32 * 31.0;
    draw_home_gradient(
        frame,
        rect(x, 68.0, 416.0, height),
        [
            Color {
                red: 20,
                green: 53,
                blue: 74,
                alpha: 250,
            },
            Color {
                red: 10,
                green: 29,
                blue: 46,
                alpha: 250,
            },
            Color {
                red: 8,
                green: 23,
                blue: 37,
                alpha: 250,
            },
            Color {
                red: 7,
                green: 20,
                blue: 32,
                alpha: 250,
            },
        ],
    );
    let title = menu
        .family
        .map_or("Wireless Controller Settings", Family::label);
    label(frame, x + 14.0, 77.0, title, 1.3, WHITE);
    for (index, &row) in rows.iter().enumerate() {
        let bounds = wireless_control_bounds(frame.logical_width(), index, row);
        let focused = menu.focus == index;
        let value = match row {
            Row::Family(family) => family.label().into(),
            Row::Idle if menu.family == Some(Family::JoyCon) => alloc::format!(
                "Auto-disconnect: {}  (Left / Right)",
                idle_label(idle_seconds)
            ),
            Row::Idle => alloc::format!(
                "Auto power-off: {}  (Left / Right)",
                idle_label(idle_seconds)
            ),
            Row::Rumble => alloc::format!(
                "Rumble, all Wii Remotes: {}",
                if rumble { "On" } else { "Off" }
            ),
            Row::Sideways => {
                let row = wireless_row_bounds(frame.logical_width(), index);
                let y = row.y + (row.height - 15.0) * 0.5;
                label(frame, row.x, y, "Sideways remote", 1.0, ROSTER_MUTED);
                if sideways == Some(true) {
                    draw_wireless_enabled_toggle(frame, bounds, focused);
                    continue;
                }
                "Off".into()
            }
            Row::Connect => "Connect Wii Remote".into(),
            Row::Disconnect => "Disconnect all Wii Remotes".into(),
            Row::Reconnect if reconnecting => "Done reconnecting".into(),
            Row::Reconnect => "Reconnect in player order".into(),
            Row::Join => "Join both Joy-Cons (upright)".into(),
            Row::Split => "Use separately (sideways)".into(),
            Row::DisconnectJoyCon { right: false } => "Probe: Disconnect left Joy-Con".into(),
            Row::DisconnectJoyCon { right: true } => "Probe: Disconnect right Joy-Con".into(),
            Row::Test => "Test connected controller".into(),
            Row::Back => "Back".into(),
        };
        home_roster_button(frame, bounds, &value, focused, true);
    }
    let hint = notice.unwrap_or(match menu.family {
        Some(Family::WiiRemote) => "Changes apply for this session.",
        Some(Family::JoyCon) => "Changes apply for this session.",
        Some(Family::Xbox) => "Xbox Bluetooth pairing is not verified on Wii.",
        Some(Family::Generic) => "Only connected controllers can be tested here.",
        None => "Choose a controller type.",
    });
    label(
        frame,
        x + 14.0,
        118.0 + rows.len() as f32 * 31.0,
        hint,
        0.88,
        PALE,
    );
}

fn draw_wireless_enabled_toggle(frame: &mut impl MenuCanvas, bounds: Rect, focused: bool) {
    const RING: f32 = 2.0;
    let ring = rect(
        bounds.x - RING,
        bounds.y - RING,
        bounds.width + 2.0 * RING,
        bounds.height + 2.0 * RING,
    );
    if focused {
        draw_home_focus_glow(frame, ring);
    }
    frame.fill(ring, Color::rgb(0x6c, 0xc4, 0xff));
    let top = if focused {
        Color::rgb(0x8c, 0xc8, 0xe6)
    } else {
        Color::rgb(0x5a, 0x94, 0xb4)
    };
    let mid = Color::rgb(0x2d, 0x68, 0x82);
    let bottom = Color::rgb(0x1d, 0x4a, 0x60);
    draw_home_gradient(frame, bounds, [top, mid, bottom, bottom]);
    centered(
        frame,
        bounds.x + bounds.width / 2.0,
        bounds.y + (bounds.height - 15.0) * 0.5,
        "On",
        1.0,
        WHITE,
    );
}

const DETAILS_WIDTH: f32 = 400.0;
const DETAILS_TOP: f32 = 98.0;

fn details_left(width: u16) -> f32 {
    (f32::from(width) - DETAILS_WIDTH) / 2.0
}

fn remote_details_bounds(width: u16, action: RemoteDetailsAction) -> Rect {
    use RemoteDetailsAction::*;
    let x = details_left(width) + 12.0;
    let (dx, dy, w) = match action {
        Rumble => (0.0, 110.0, 164.0),
        VolumeDown => (252.0, 110.0, 54.0),
        VolumeUp => (319.0, 110.0, 56.0),
        Test => (0.0, 150.0, 110.0),
        Calibrate => (122.0, 150.0, 120.0),
        Disconnect => (254.0, 150.0, 121.0),
        Back => (0.0, 218.0, 124.0),
    };
    rect(x + dx, DETAILS_TOP + dy, w, 28.0)
}

pub fn remote_details_button_at(width: u16, x: f32, y: f32) -> Option<RemoteDetailsAction> {
    RemoteDetailsAction::ORDER.into_iter().find(|action| {
        let bounds = remote_details_bounds(width, *action);
        (bounds.x..bounds.right()).contains(&x) && (bounds.y..bounds.bottom()).contains(&y)
    })
}

pub fn remote_details_back_at(width: u16, x: f32, y: f32) -> bool {
    remote_details_button_at(width, x, y) == Some(RemoteDetailsAction::Back)
}

pub fn draw_wii_remote_details(
    frame: &mut impl MenuCanvas,
    slot: u8,
    details: Option<WiiRemoteDetails>,
    controls: RemoteSession,
    focus: RemoteDetailsAction,
    calibration: Option<CalibrationStatus>,
    message: Option<&str>,
) {
    let x = details_left(frame.logical_width());
    let y = DETAILS_TOP;
    draw_home_gradient(frame, rect(x, y, DETAILS_WIDTH, 258.0), PANEL_GRADIENT);
    label(
        frame,
        x + 12.0,
        y + 11.0,
        &alloc::format!("Player {} Wii Remote", slot + 1),
        1.4,
        WHITE,
    );
    frame.fill(rect(x + 12.0, y + 43.0, DETAILS_WIDTH - 24.0, 1.0), KEY);
    if let Some(details) = details {
        for (offset, name, value) in [
            (
                58.0,
                "Battery",
                alloc::format!("{}%", details.battery_percent),
            ),
            (
                88.0,
                "Extension",
                alloc::string::String::from(details.extension.label()),
            ),
        ] {
            label(frame, x + 12.0, y + offset, name, 1.0, ROSTER_MUTED);
            label(frame, x + 150.0, y + offset, &value, 1.0, WHITE);
        }
    } else {
        label(
            frame,
            x + 12.0,
            y + 58.0,
            "Wii Remote unavailable",
            1.0,
            PALE,
        );
    }
    if details.is_some() {
        let volume = alloc::format!("Vol {}/10", controls.volume);
        label(frame, x + 186.0, y + 118.0, &volume, 0.74, WHITE);
    }
    for action in RemoteDetailsAction::ORDER {
        use RemoteDetailsAction::*;
        if details.is_none() && action != Back {
            continue;
        }
        let caption = match action {
            Back => "Back",
            Rumble => {
                if controls.rumble {
                    "Rumble: On"
                } else {
                    "Rumble: Off"
                }
            }
            VolumeDown => "-",
            VolumeUp => "+",
            Test => "Test",
            Calibrate => "Calibrate",
            Disconnect => "Disconnect",
        };
        home_roster_button(
            frame,
            remote_details_bounds(frame.logical_width(), action),
            caption,
            action == focus,
            action.enabled(details.is_some(), controls),
        );
    }
    let calibration = calibration.map(|status| match status {
        CalibrationStatus::Waiting(sec) => alloc::format!("Set the Remote down: {sec} s"),
        CalibrationStatus::Measuring(pct) => alloc::format!("Measuring level: {pct}%"),
        CalibrationStatus::Ready([x, y, z]) => alloc::format!("Level: {x}, {y}, {z}"),
        CalibrationStatus::NoSamples => alloc::string::String::from("No valid motion samples"),
    });
    if let Some(status) = calibration.as_deref().or(message) {
        label(frame, x + 12.0, y + 191.0, status, 0.93, WHITE);
    }
}

const LIVE_TOP: f32 = 78.0;
const LIVE_WIDTH: f32 = PANEL_WIDTH;
const LIVE_FOOTER_Y: f32 = LIVE_TOP + 230.0;
const LIVE_HIGHLIGHT: Color = Color::rgb(111, 210, 255);

fn live_test_controls(width: u16) -> [(LiveTestAction, Rect); 2] {
    let x = panel_left(width) + PADDING;
    [
        (LiveTestAction::Back, rect(x, LIVE_FOOTER_Y, 144.0, 28.0)),
        (
            LiveTestAction::Speaker,
            rect(x + 154.0, LIVE_FOOTER_Y, 216.0, 28.0),
        ),
    ]
}

pub fn live_test_button_at(width: u16, x: f32, y: f32) -> Option<LiveTestAction> {
    live_test_controls(width)
        .into_iter()
        .find_map(|(action, bounds)| {
            ((bounds.x..bounds.right()).contains(&x) && (bounds.y..bounds.bottom()).contains(&y))
                .then_some(action)
        })
}

const DPAD: [(&str, Buttons); 4] = [
    ("Up", Buttons::UP),
    ("Down", Buttons::DOWN),
    ("Left", Buttons::LEFT),
    ("Right", Buttons::RIGHT),
];
const FACE: [(&str, Buttons); 4] = [
    ("A", Buttons::A),
    ("B", Buttons::B),
    ("X", Buttons::X),
    ("Y", Buttons::Y),
];
const STANDARD_BUTTONS: [(&str, Buttons); 21] = [
    FACE[0],
    FACE[1],
    FACE[2],
    FACE[3],
    ("Start", Buttons::START),
    ("Select", Buttons::SELECT),
    ("HOME", Buttons::HOME),
    DPAD[0],
    DPAD[1],
    DPAD[2],
    DPAD[3],
    ("L Stick", Buttons::L_STICK),
    ("R Stick", Buttons::R_STICK),
    ("Capture", Buttons::CAPTURE),
    ("L", Buttons::L),
    ("R", Buttons::R),
    ("ZL", Buttons::ZL),
    ("ZR", Buttons::ZR),
    ("SL", Buttons::SL),
    ("SR", Buttons::SR),
    ("Z", Buttons::Z),
];
const GAMECUBE_BUTTONS: [(&str, Buttons); 12] = [
    FACE[0],
    FACE[1],
    FACE[2],
    FACE[3],
    ("L", Buttons::L),
    ("R", Buttons::R),
    ("Z", Buttons::Z),
    DPAD[0],
    DPAD[1],
    DPAD[2],
    DPAD[3],
    ("Start", Buttons::START),
];
const WII_REMOTE_BUTTONS: [(&str, Buttons); 13] = [
    FACE[0],
    FACE[1],
    ("1", Buttons::X),
    ("2", Buttons::Y),
    ("+", Buttons::START),
    ("-", Buttons::SELECT),
    ("HOME", Buttons::HOME),
    DPAD[0],
    DPAD[1],
    DPAD[2],
    DPAD[3],
    ("C", Buttons::L),
    ("Z", Buttons::Z),
];

fn test_buttons(
    kind: ControllerKind,
    caps: ControllerCapabilities,
) -> &'static [(&'static str, Buttons)] {
    match kind {
        ControllerKind::GameCube => &GAMECUBE_BUTTONS,
        ControllerKind::WiiRemote if caps.expansion => &WII_REMOTE_BUTTONS,
        ControllerKind::WiiRemote => &WII_REMOTE_BUTTONS[..11],
        _ => &STANDARD_BUTTONS,
    }
}

fn draw_live_stick(frame: &mut impl MenuCanvas, x: f32, y: f32, name: &str, axis: (i16, i16)) {
    const SIDE: f32 = 65.0;
    let mid = SIDE / 2.0;
    let norm = |value: i16| f32::from(value).clamp(-32767.0, 32767.0) / 32767.0;
    frame.fill(rect(x, y, SIDE, SIDE), KEY);
    frame.fill(rect(x + 1.0, y + 1.0, SIDE - 2.0, SIDE - 2.0), NAVY);
    frame.fill(rect(x + mid, y + 1.0, 1.0, SIDE - 2.0), KEY);
    frame.fill(rect(x + 1.0, y + mid, SIDE - 2.0, 1.0), KEY);
    let dot_x = x + mid + norm(axis.0) * (mid - 5.0);
    let dot_y = y + mid - norm(axis.1) * (mid - 5.0);
    frame.fill(rect(dot_x - 3.5, dot_y - 3.5, 7.0, 7.0), LIVE_HIGHLIGHT);
    centered(frame, x + mid, y + SIDE + 4.0, name, 0.8, PALE);
}

pub fn draw_live_controller_test(
    frame: &mut impl MenuCanvas,
    test: &LiveControllerTest,
    snapshot: &ControllerSnapshot,
    speaker_available: bool,
) {
    let x = panel_left(frame.logical_width());
    let y = LIVE_TOP;
    let left = x + PADDING;
    let right = left + 354.0;
    let state = test.sample(snapshot);
    draw_home_gradient(frame, rect(x, y, LIVE_WIDTH, 282.0), PANEL_GRADIENT);
    label(
        frame,
        left,
        y + 8.0,
        &alloc::format!("Player {} Test", test.slot + 1),
        1.5,
        WHITE,
    );
    label(
        frame,
        left,
        y + 38.0,
        device_art(test.player.kind).0,
        1.0,
        PALE,
    );
    if let Some(state) = state {
        let caps = snapshot
            .metadata(state.source)
            .unwrap_or_default()
            .capabilities;
        label(frame, left, y + 68.0, "Buttons", 1.1, WHITE);
        for (index, &(name, button)) in test_buttons(state.kind, caps).iter().enumerate() {
            let x = left + (index % 7) as f32 * 48.0;
            let y = y + 91.0 + (index / 7) as f32 * 33.0;
            let held = state.buttons.contains(button);
            frame.fill(
                rect(x, y, 44.0, 25.0),
                if held { LIVE_HIGHLIGHT } else { KEY },
            );
            centered(
                frame,
                x + 22.0,
                y + 5.0,
                name,
                0.79,
                if held { INK } else { PALE },
            );
        }
        label(frame, right, y + 68.0, "Sticks & Triggers", 1.1, WHITE);
        let axes = state.axes;
        let mut x = right;
        for (enabled, name, axis) in [
            (caps.left_stick, "Left", (axes.left_x, axes.left_y)),
            (
                caps.right_stick,
                if state.kind == ControllerKind::GameCube {
                    "C Stick"
                } else {
                    "Right"
                },
                (axes.right_x, axes.right_y),
            ),
        ] {
            if enabled {
                draw_live_stick(frame, x, y + 93.0, name, axis);
                x += 82.0;
            }
        }
        if caps.triggers {
            for (index, (name, value)) in [("L", axes.left_trigger), ("R", axes.right_trigger)]
                .into_iter()
                .enumerate()
            {
                let y = y + 179.0 + index as f32 * 17.0;
                label(frame, right, y, name, 0.85, PALE);
                frame.fill(rect(right + 22.0, y + 5.0, 125.0, 5.0), KEY);
                if value != 0 {
                    frame.fill(
                        rect(right + 22.0, y + 5.0, 125.0 * f32::from(value) / 255.0, 5.0),
                        LIVE_HIGHLIGHT,
                    );
                }
            }
        } else if !caps.left_stick && !caps.right_stick {
            label(
                frame,
                right,
                y + 95.0,
                "No analog inputs",
                0.9,
                ROSTER_MUTED,
            );
        }
    } else {
        label(frame, left, y + 81.0, "Controller disconnected", 1.1, WHITE);
        label(
            frame,
            left,
            y + 105.0,
            "Return to Controllers to select a device.",
            0.95,
            PALE,
        );
    }
    for (action, bounds) in live_test_controls(frame.logical_width()) {
        match action {
            LiveTestAction::Back => {
                let caption = crate::joycon_menu::JoyConMenuProfile::for_kind(test.player.kind)
                    .map_or("Back  (Hold B)", |profile| profile.back_hold_label());
                home_roster_button(frame, bounds, caption, false, true)
            }
            LiveTestAction::Speaker if speaker_available => {
                home_roster_button(frame, bounds, "Speaker Test (Hold + and -)", false, true);
            }
            _ => {}
        }
    }
}

const REMOTE: &[&str] = &[
    ".#####.", "#######", "###+###", "##+++##", "###+###", "#######", "###++##", "#######",
    "##+#+##", "#######", "###++##", "###++##", "#######", "#++####", ".#####.",
];
const JOY_CON: &[&str] = &[
    ".#####", "######", "##++##", "#++++#", "##++##", "######", "###++#", "##+##+", "###++#",
    "######", "####+#", ".#####",
];
const GAMEPAD: &[&str] = &[
    "..####............####..",
    ".######################.",
    ".##################+###.",
    "####++##########+###+###",
    "###++++###########++####",
    "####++###++#############",
    "########++++###++#######",
    "#####.###++###++++.#####",
    "####...........++...####",
    ".##..................##.",
];
const GAMECUBE: &[&str] = &[
    "...........##...........",
    "...........##...........",
    "..#####....##....#####..",
    ".######################.",
    ".###+++#########+##+###.",
    "###+++++##########+++###",
    "####+++##########+++++##",
    "#######+###++#####+++###",
    "######+++#######++######",
    "#####..+.......++++#####",
    "####............++..####",
    ".##..................##.",
];

/// Draw the stand-alone Controllers screen in the app's logical coordinates.
pub fn draw_controller_dashboard(frame: &mut impl MenuCanvas, dashboard: &ControllerDashboard) {
    let full = f32::from(frame.logical_width());
    let content = (full - 64.0).min(640.0);
    let left = (full - content) / 2.0;
    let right = left + content;

    frame.fill(rect(0.0, 0.0, full, 480.0), NAVY);
    label(frame, left, 48.0, "Controllers", 3.0, WHITE);
    for (distance, art) in [(125.0, REMOTE), (84.0, JOY_CON), (29.0, GAMEPAD)] {
        silhouette(frame, right - distance, 58.0, art, 2.0, WHITE, BLUE);
    }

    frame.fill(rect(0.0, 101.0, full, 247.0), PALE);
    frame.fill(rect(0.0, 101.0, full, 2.0), BORDER);

    let gap = 10.0;
    let card_width = (content - gap * 3.0) / 4.0;
    for (index, player) in dashboard.slots().iter().enumerate() {
        let x = left + index as f32 * (card_width + gap);
        let center = x + card_width / 2.0;
        match index {
            0 => join_hint(frame, center, "Wii Remote", ["1", "2"]),
            1 => join_hint(frame, center, "Wireless Pad", ["L", "R"]),
            2 => join_hint(frame, center, "Single Joy-Con", ["SL", "SR"]),
            _ => {
                centered(frame, center, 116.0, "GameCube", 1.5, INK);
                centered(frame, center, 137.0, "Auto by port", 1.5, MUTED);
            }
        }
        player_card(
            frame,
            x,
            card_width,
            index + 1,
            *player,
            dashboard.connections()[index],
        );
    }
    let full_roster = dashboard.is_full();
    if let Some(status) = dashboard.status() {
        centered(frame, full / 2.0, 327.0, status, 1.5, INK);
    }

    let ready = dashboard.slots().iter().any(Option::is_some);
    let mid = full / 2.0;
    frame.fill(rect(0.0, 348.0, full, 67.0), NAVY);
    frame.fill(rect(0.0, 348.0, full, 2.0), BLUE);
    frame.fill(
        rect(left, 359.0, 164.0, 48.0),
        if ready { BLUE } else { KEY },
    );
    action(frame, left + 82.0, "Ready", "Start / Plus");
    action(
        frame,
        mid + 22.0,
        "Find Controllers",
        if full_roster {
            "Roster full"
        } else {
            "Down / Up / Red Wii SYNC"
        },
    );
    action(frame, right - 70.0, "Back", "Home/Capture/B");
    pairing_summary(frame, left + 10.0, 420.0);
}

fn pairing_summary(frame: &mut impl MenuCanvas, x: f32, y: f32) {
    label(frame, x, y, "Bluetooth: Find, then hold Pair.", 1.0, PALE);
    label(
        frame,
        x,
        y + 13.0,
        "Wii Remote: red SYNC on Wii and remote.",
        1.0,
        PALE,
    );
    label(
        frame,
        x,
        y + 26.0,
        "Paired: press L+R to reconnect.",
        1.0,
        PALE,
    );
}

fn connection_label(connection: ControllerConnection, source: ControllerSource) -> &'static str {
    match (connection, source) {
        (ControllerConnection::Wired, ControllerSource::UsbHid(_)) => "Wired USB",
        (ControllerConnection::Wired, _) => "Wired",
        (ControllerConnection::Wireless, _) => "Wireless",
        (ControllerConnection::Unknown, _) => "Link unknown",
    }
}

fn player_card(
    frame: &mut impl MenuCanvas,
    x: f32,
    width: f32,
    player: usize,
    entry: Option<RosterPlayer>,
    connection: ControllerConnection,
) {
    let center = x + width / 2.0;
    let y = 166.0;
    let height = 150.0;
    let outline = if entry.is_some() { BLUE } else { BORDER };
    frame.fill(rect(x, y, width, height), outline);
    frame.fill(rect(x + 2.0, y + 2.0, width - 4.0, height - 4.0), WHITE);

    if let Some(entry) = entry {
        let (device, art) = device_art(entry.kind);
        frame.fill(rect(x + 7.0, y + 7.0, 32.0, 17.0), BLUE);
        centered(
            frame,
            x + 23.0,
            y + 10.0,
            &alloc::format!("P{player}"),
            1.5,
            WHITE,
        );
        silhouette(frame, center, y + 61.0, art, 3.0, INK, PALE);
        centered(frame, center, y + 99.0, device, 1.5, INK);

        let (background, foreground) = if connection == ControllerConnection::Wired {
            (KEY, WHITE)
        } else {
            (PALE, BLUE)
        };
        frame.fill(rect(x + 2.0, y + 123.0, width - 4.0, 25.0), background);
        centered(
            frame,
            center,
            y + 130.0,
            connection_label(connection, entry.id.source),
            1.5,
            foreground,
        );
    } else {
        centered(
            frame,
            center,
            y + 42.0,
            &alloc::format!("{player}"),
            7.0,
            MUTED,
        );
        centered(frame, center, y + 130.0, "Open", 1.5, MUTED);
    }
}

fn device_art(kind: ControllerKind) -> (&'static str, &'static [&'static str]) {
    match kind {
        ControllerKind::GameCube => ("GameCube", GAMECUBE),
        ControllerKind::WiiRemote => ("Wii Remote", REMOTE),
        ControllerKind::WiiClassic => ("Classic", GAMEPAD),
        ControllerKind::WiiUPro => ("Wii U Pro", GAMEPAD),
        ControllerKind::SwitchPro => ("Switch Pro Controller", GAMEPAD),
        ControllerKind::JoyConLeft => ("Joy-Con (L)", JOY_CON),
        ControllerKind::JoyConRight => ("Joy-Con (R)", JOY_CON),
        ControllerKind::JoyConPair => ("Joy-Con Pair", GAMEPAD),
        ControllerKind::XboxOne => ("Xbox Wireless Controller", GAMEPAD),
        ControllerKind::GenericUsbHid => ("USB HID", GAMEPAD),
        ControllerKind::GenericBluetoothHid => ("Bluetooth HID", GAMEPAD),
        _ => ("Gamepad", GAMEPAD),
    }
}

fn join_hint(frame: &mut impl MenuCanvas, x: f32, device: &str, buttons: [&str; 2]) {
    centered(frame, x, 116.0, device, 1.5, INK);
    centered(frame, x, 137.0, "+", 1.5, INK);
    for (offset, button) in [-21.0, 21.0].into_iter().zip(buttons) {
        let center = x + offset;
        frame.fill(rect(center - 13.0, 132.0, 26.0, 21.0), BLUE);
        centered(frame, center, 137.0, button, 1.5, WHITE);
    }
}

fn action(frame: &mut impl MenuCanvas, x: f32, name: &str, controls: &str) {
    centered(frame, x, 364.0, name, 2.0, WHITE);
    centered(frame, x, 386.0, controls, 1.5, PALE);
}

// An outlined strip keeps dark shell colors visible without painting over
// the label. A missing half leaves its own space blank rather than stretching
// the other Joy-Con's color or inventing a fallback.
fn draw_controller_colors(
    frame: &mut impl MenuCanvas,
    card: Rect,
    kind: ControllerKind,
    colors: ControllerColors,
) {
    const GAP: f32 = 4.0;
    let paired = kind == ControllerKind::JoyConPair;
    let span = card.width - 2.0 * CARD_LABEL_INSET;
    let width = if paired { (span - GAP) / 2.0 } else { span };
    let y = card.bottom() - 3.0 - CARD_COLOR_HEIGHT;
    for (index, color) in colors
        .into_iter()
        .take(if paired { 2 } else { 1 })
        .enumerate()
    {
        let Some(color) = color else { continue };
        let x = card.x + CARD_LABEL_INSET + index as f32 * (width + GAP);
        let [r, g, b] = color.body;
        frame.fill(rect(x, y, width, CARD_COLOR_HEIGHT), BORDER);
        frame.fill(
            rect(x + 1.0, y + 1.0, width - 2.0, CARD_COLOR_HEIGHT - 2.0),
            Color::rgb(r, g, b),
        );
    }
}

fn label(frame: &mut impl MenuCanvas, x: f32, y: f32, value: &str, scale: f32, color: Color) {
    frame.draw_text(x, y, value, scale, color, false);
}

fn centered(frame: &mut impl MenuCanvas, x: f32, y: f32, value: &str, scale: f32, color: Color) {
    frame.draw_text(x, y, value, scale, color, true);
}

fn silhouette(
    frame: &mut impl MenuCanvas,
    x: f32,
    y: f32,
    rows: &[&str],
    scale: f32,
    body: Color,
    detail: Color,
) {
    let x = x - rows[0].len() as f32 * scale / 2.0;
    let y = y - rows.len() as f32 * scale / 2.0;
    for (row, pixels) in rows.iter().enumerate() {
        let mut column = 0;
        for run in pixels.as_bytes().chunk_by(|a, b| a == b) {
            let color = match run[0] {
                b'#' => Some(body),
                b'+' => Some(detail),
                _ => None,
            };
            if let Some(color) = color {
                frame.fill(
                    rect(
                        x + column as f32 * scale,
                        y + row as f32 * scale,
                        run.len() as f32 * scale,
                        scale,
                    ),
                    color,
                );
            }
            column += run.len();
        }
    }
}

#[cfg(test)]
mod overlay_tests {
    use super::*;
    use alloc::{string::String, vec::Vec};

    struct RecordingCanvas {
        logical_width: u16,
        fills: Vec<Fill>,
        text_runs: Vec<Text>,
    }

    struct Fill {
        bounds: Rect,
        color: Color,
    }

    struct Text {
        x: f32,
        y: f32,
        value: String,
    }

    impl Default for RecordingCanvas {
        fn default() -> Self {
            Self {
                logical_width: 640,
                fills: Vec::new(),
                text_runs: Vec::new(),
            }
        }
    }

    impl MenuCanvas for RecordingCanvas {
        fn logical_width(&self) -> u16 {
            self.logical_width
        }

        fn fill(&mut self, bounds: Rect, color: Color) {
            self.fills.push(Fill { bounds, color });
        }

        fn draw_text(&mut self, x: f32, y: f32, text: &str, _: f32, _: Color, _: bool) {
            self.text_runs.push(Text {
                x,
                y,
                value: text.into(),
            });
        }
    }

    #[test]
    fn standalone_dashboard_renders_on_a_non_hbc_canvas() {
        for logical_width in [640, 852] {
            let mut frame = RecordingCanvas {
                logical_width,
                ..RecordingCanvas::default()
            };
            draw_controller_dashboard(&mut frame, &ControllerDashboard::default());
            assert_eq!(
                frame.fills[0].bounds,
                rect(0.0, 0.0, f32::from(logical_width), 480.0)
            );
            for label in [
                "Controllers",
                "Find Controllers",
                "Ready",
                "Start / Plus",
                "Back",
                "Home/Capture/B",
            ] {
                assert!(frame.text_runs.iter().any(|run| run.value == label));
            }
        }
    }

    #[test]
    fn roster_color_strip_runs_below_the_label_and_keeps_each_pair_half_in_place() {
        let mut frame = RecordingCanvas::default();
        let card = controller_card_bounds(640, 1);
        let pair = ControllerKind::JoyConPair;
        let left = ogc_controller::SwitchColors {
            body: [0xff, 0x90, 0xa0],
            buttons: [0; 3],
        };
        let right = ogc_controller::SwitchColors {
            body: [0xf4, 0xe0, 0x40],
            buttons: [0; 3],
        };
        draw_controller_colors(&mut frame, card, pair, [Some(left), Some(right)]);
        assert_eq!(frame.fills[1].color, Color::rgb(0xff, 0x90, 0xa0));
        assert_eq!(frame.fills[3].color, Color::rgb(0xf4, 0xe0, 0x40));
        let left_bounds = frame.fills[0].bounds;
        let right_bounds = frame.fills[2].bounds;
        assert_eq!(left_bounds.width, right_bounds.width);
        assert!(left_bounds.right() < right_bounds.x);
        assert!(left_bounds.y > card.y + CARD_DEVICE_Y + 15.0);
        assert!(left_bounds.bottom() < card.bottom());
        assert_eq!(right_bounds.right(), card.right() - CARD_LABEL_INSET);

        frame.fills.clear();
        draw_controller_colors(&mut frame, card, pair, [None, Some(right)]);
        assert_eq!(frame.fills.len(), 2);
        assert_eq!(frame.fills[0].bounds, right_bounds);

        frame.fills.clear();
        draw_controller_colors(
            &mut frame,
            card,
            ControllerKind::JoyConRight,
            [Some(right), None],
        );
        assert_eq!(frame.fills.len(), 2);
        assert_eq!(frame.fills[0].bounds.x, left_bounds.x);
        assert_eq!(frame.fills[0].bounds.right(), right_bounds.right());

        frame.fills.clear();
        draw_controller_colors(&mut frame, card, pair, [None; 2]);
        assert!(frame.fills.is_empty());
    }

    #[test]
    fn home_roster_renders_the_current_failure_code_and_not_a_previous_connection() {
        use crate::controller_dashboard::BluetoothScan;
        use ogc_bt_sync::{
            AuthenticationFailureSource, AuthenticationTrace, BluetoothControllerName,
            ConnectionFailure, ConnectionFailureDetail, ConnectionStage, PairingStep,
        };

        let mut dashboard = ControllerDashboard::default();
        let trace = ConnectionFailure {
            sequence: 4,
            name: BluetoothControllerName::from_reported_name(b"Joy-Con (R)"),
            stage: ConnectionStage::Authentication,
            detail: ConnectionFailureDetail::Hci(5),
            authentication: Some(AuthenticationTrace {
                source: AuthenticationFailureSource::AuthenticationComplete,
                step: PairingStep::LegacyPin,
                simple_pairing: false,
                simple_pairing_supported: Some(false),
                pin_reply_acknowledged: true,
            }),
        };
        let start = BluetoothScan::default();
        let failed = BluetoothScan {
            last_connection_failure: Some(trace),
            connection_attempts: 1,
            ..start
        };
        dashboard.request_discovery(|| (true, start)).unwrap();
        dashboard.observe_discovery(failed);
        let mut frame = RecordingCanvas::default();
        draw_controller_roster_panel(&mut frame, &dashboard, HomeRosterFocus::Scan, None);
        assert!(
            frame
                .text_runs
                .iter()
                .any(|run| run.value == "Joy-Con (R): Auth done 0x05, PIN ack, SSP n/a.")
        );

        dashboard.request_discovery(|| (true, failed)).unwrap();
        dashboard.observe_discovery(failed);
        assert_eq!(
            dashboard.status(),
            Some("Scan ended. No new controller connected.")
        );
    }

    #[test]
    fn home_roster_renders_the_named_connection_notice() {
        use crate::controller_dashboard::BluetoothScan;
        use ogc_bt_sync::BluetoothControllerName;

        let mut dashboard = ControllerDashboard::default();
        dashboard
            .request_discovery(|| (true, BluetoothScan::default()))
            .unwrap();
        dashboard.observe_discovery(BluetoothScan {
            searching: true,
            connecting: true,
            connecting_name: BluetoothControllerName::from_reported_name(b"Joy-Con (R)"),
            ..BluetoothScan::default()
        });
        let mut frame = RecordingCanvas::default();
        draw_controller_roster_panel(&mut frame, &dashboard, HomeRosterFocus::Scan, None);
        assert!(
            frame
                .text_runs
                .iter()
                .any(|run| run.value == "Connecting to Joy-Con (R)...")
        );
    }

    #[test]
    fn disconnected_input_test_shows_back_without_live_or_speaker_controls() {
        let test = LiveControllerTest::new(
            RosterPlayer {
                id: ogc_controller::ControllerId {
                    source: ControllerSource::WiiBluetooth(0),
                    generation: 1,
                },
                kind: ControllerKind::WiiRemote,
            },
            1,
        );
        let mut frame = RecordingCanvas::default();
        draw_live_controller_test(&mut frame, &test, &ControllerSnapshot::empty(), false);
        for value in ["Player 2 Test", "Controller disconnected", "Back  (Hold B)"] {
            assert!(
                frame.text_runs.iter().any(|run| run.value == value),
                "{value}"
            );
        }
        assert!(
            !frame
                .text_runs
                .iter()
                .any(|run| run.value == "Buttons" || run.value.contains("Speaker Test"))
        );
        for (action, bounds) in live_test_controls(frame.logical_width) {
            assert_eq!(
                live_test_button_at(frame.logical_width, bounds.x + 1.0, bounds.y + 1.0),
                Some(action)
            );
            assert!(bounds.bottom() < 384.0);
        }
    }

    #[test]
    fn remote_details_show_live_values_and_match_the_back_hitbox() {
        let mut frame = RecordingCanvas::default();
        let details = WiiRemoteDetails::new(
            104,
            crate::controller_dashboard::WiiRemoteExtension::Nunchuk,
        );
        draw_wii_remote_details(
            &mut frame,
            1,
            Some(details),
            RemoteSession::default(),
            RemoteDetailsAction::Back,
            Some(CalibrationStatus::Measuring(42)),
            None,
        );
        for label in [
            "Player 2 Wii Remote",
            "Battery",
            "50%",
            "Extension",
            "Nunchuk",
            "Back",
            "Rumble: On",
            "Vol 10/10",
            "Calibrate",
            "Disconnect",
            "Measuring level: 42%",
        ] {
            assert!(
                frame.text_runs.iter().any(|run| run.value == label),
                "{label}"
            );
        }
        for width in [640, 852] {
            for action in RemoteDetailsAction::ORDER {
                let bounds = remote_details_bounds(width, action);
                assert_eq!(
                    remote_details_button_at(width, bounds.x + 1.0, bounds.y + 1.0),
                    Some(action)
                );
                for other in RemoteDetailsAction::ORDER {
                    if action != other {
                        assert!(
                            bounds
                                .intersect(remote_details_bounds(width, other))
                                .is_none()
                        );
                    }
                }
            }
        }
        let back = remote_details_bounds(frame.logical_width, RemoteDetailsAction::Back);
        assert!(remote_details_back_at(
            frame.logical_width,
            back.x + 1.0,
            back.y + 1.0
        ));
        assert!(!remote_details_back_at(
            frame.logical_width,
            back.right(),
            back.y + 1.0
        ));

        frame.text_runs.clear();
        draw_wii_remote_details(
            &mut frame,
            1,
            None,
            RemoteSession::default(),
            RemoteDetailsAction::Back,
            None,
            None,
        );
        assert!(
            frame
                .text_runs
                .iter()
                .any(|run| run.value == "Wii Remote unavailable")
        );
        assert!(!frame.text_runs.iter().any(|run| run.value == "50%"));
    }

    #[test]
    fn sideways_label_is_not_a_pointer_target_and_status_follows_current_value() {
        use crate::wireless_settings::{Family, Menu, Row};
        for logical_width in [640, 852] {
            let mut menu = Menu {
                family: Some(Family::WiiRemote),
                focus: 0,
            };
            let rows = menu.rows_with_sideways(true);
            let index = rows.iter().position(|&row| row == Row::Sideways).unwrap();
            menu.focus = index;
            for (value, expected) in [
                (None, None),
                (Some(false), Some("Off")),
                (Some(true), Some("On")),
            ] {
                let mut canvas = RecordingCanvas {
                    logical_width,
                    ..RecordingCanvas::default()
                };
                draw_wireless_settings_with_sideways(
                    &mut canvas,
                    menu,
                    300,
                    true,
                    false,
                    None,
                    value,
                );
                let label = canvas
                    .text_runs
                    .iter()
                    .find(|run| run.value == "Sideways remote");
                assert_eq!(label.is_some(), expected.is_some());
                if let (Some(label), Some(expected)) = (label, expected) {
                    let control = canvas
                        .text_runs
                        .iter()
                        .find(|run| run.value == expected)
                        .unwrap();
                    assert!(label.x < control.x);
                    assert_eq!(label.y, control.y);
                    assert_eq!(
                        wireless_settings_row_at_for(logical_width, rows, label.x, label.y),
                        None
                    );
                    assert_eq!(
                        wireless_settings_row_at_for(logical_width, rows, control.x, control.y),
                        Some(index)
                    );
                    let bounds = wireless_control_bounds(logical_width, index, Row::Sideways);
                    assert_eq!(
                        canvas
                            .fills
                            .iter()
                            .any(|fill| fill.color == Color::rgb(0x6c, 0xc4, 0xff)),
                        value == Some(true)
                    );
                    for (x, y) in [
                        (bounds.x - 1.0, bounds.y),
                        (bounds.right(), bounds.y),
                        (bounds.x, bounds.y - 1.0),
                        (bounds.x, bounds.bottom()),
                    ] {
                        assert_eq!(
                            wireless_settings_row_at_for(logical_width, rows, x, y),
                            None
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn disconnect_all_is_in_wii_remote_settings_not_the_family_picker() {
        use crate::wireless_settings::{Family, Menu};
        let mut frame = RecordingCanvas::default();
        for family in [None, Some(Family::WiiRemote), Some(Family::JoyCon)] {
            frame.text_runs.clear();
            draw_wireless_settings(
                &mut frame,
                Menu { family, focus: 0 },
                300,
                true,
                false,
                None,
            );
            assert_eq!(
                frame
                    .text_runs
                    .iter()
                    .any(|run| run.value == "Disconnect all Wii Remotes"),
                family == Some(Family::WiiRemote)
            );
        }
    }

    #[test]
    fn order_editor_draws_only_apply_and_uses_the_same_pointer_bounds() {
        let mut dashboard = ControllerDashboard::default();
        dashboard.open_panel();
        dashboard.start_player_order();
        for logical_width in [640, 852] {
            let mut canvas = RecordingCanvas {
                logical_width,
                ..RecordingCanvas::default()
            };
            draw_controller_roster_panel(
                &mut canvas,
                &dashboard,
                HomeRosterFocus::ChangeOrder,
                None,
            );
            assert!(
                canvas
                    .text_runs
                    .iter()
                    .any(|run| run.value == "Change Player Order")
            );
            assert!(
                canvas
                    .text_runs
                    .iter()
                    .any(|run| run.value == "Apply Order")
            );
            assert!(!canvas.text_runs.iter().any(|run| {
                ["Find", "Scan Bluetooth", "Wireless Controller Settings"]
                    .contains(&run.value.as_str())
            }));
            let apply = home_roster_button_bounds(logical_width, HomeRosterFocus::ChangeOrder);
            assert!(player_order_apply_at(logical_width, apply.x, apply.y));
            assert!(!player_order_apply_at(
                logical_width,
                apply.right(),
                apply.y
            ));
        }
    }

    #[test]
    fn integrated_panel_labels_and_hitboxes_stay_above_home_strip() {
        let dashboard = ControllerDashboard::default();
        let mut frame = RecordingCanvas::default();
        draw_controller_roster_panel(&mut frame, &dashboard, HomeRosterFocus::Scan, None);
        let buttons: alloc::vec::Vec<_> = HomeRosterFocus::buttons().collect();
        for (index, &button) in buttons.iter().enumerate() {
            let hit = home_roster_button_bounds(frame.logical_width, button);
            assert_eq!(
                home_roster_button_at(frame.logical_width, hit.x + 10.0, hit.y + 10.0),
                Some(button)
            );
            assert!(hit.x >= 32.0 && hit.right() <= 608.0 && hit.bottom() < 384.0);
            for &other in &buttons[..index] {
                let other = home_roster_button_bounds(frame.logical_width, other);
                assert!(
                    hit.x >= other.right()
                        || hit.right() <= other.x
                        || hit.y >= other.bottom()
                        || hit.bottom() <= other.y
                );
            }
        }
        assert_eq!(
            frame
                .text_runs
                .iter()
                .filter(|run| run.value == "Find")
                .count(),
            4
        );
        assert_eq!(
            frame
                .text_runs
                .iter()
                .filter(|run| run.value == "Test")
                .count(),
            4
        );
        for index in 0..4 {
            let find = home_roster_button_bounds(frame.logical_width, HomeRosterFocus::Find(index));
            let test = home_roster_button_bounds(frame.logical_width, HomeRosterFocus::Test(index));
            assert_eq!(find.y, test.y);
            assert_eq!(test.x - find.right(), CARD_INSET);
            let more = home_roster_button_bounds(frame.logical_width, HomeRosterFocus::More(index));
            assert_eq!(more.y, test.y);
            assert_eq!(more.x - test.right(), CARD_INSET);
            let card = controller_card_bounds(frame.logical_width, index);
            assert!(card.height > 45.0 && card.y + CARD_DEVICE_Y + 15.0 < card.bottom());
            assert!(find.x > card.x && more.right() < card.right());
            assert!(test.bottom() < card.y + CARD_DEVICE_Y);
            assert!(card.bottom() < PANEL_TOP + DIVIDER_Y);
        }
        assert!(
            !frame
                .text_runs
                .iter()
                .any(|run| run.value.contains("Disconnect"))
        );
        for value in [SCAN_BLUETOOTH_LABEL, "Wireless Controller Settings"] {
            assert!(
                frame.text_runs.iter().any(|run| run.value == value),
                "{value}"
            );
        }
    }
}

// A dot is transparent. A plus sign is a button, stick, or indicator.
