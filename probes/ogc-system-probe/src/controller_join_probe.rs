use alloc::{format, string::String};
use core::fmt::Write as _;

use ogc_bt_sync::HostStage;
use ogc_controller::{ControllerKind, ControllerManager};
use ogc_video as video;
use wpad_sys as wpad;

use crate::controller_join_state::{Action, JoinMenu};
use crate::probe_support::{ProbeLogger, service_power_shutdown};

fn kind_name(kind: ControllerKind) -> &'static str {
    match kind {
        ControllerKind::GameCube => "GameCube",
        ControllerKind::WiiRemote => "Wii Remote",
        ControllerKind::WiiClassic => "Classic",
        ControllerKind::WiiUPro => "Wii U Pro",
        ControllerKind::SwitchPro => "Switch Pro",
        ControllerKind::JoyConLeft | ControllerKind::JoyConRight => "Joy-Con",
        ControllerKind::JoyConPair => "Joy pair",
        ControllerKind::XboxOne => "Xbox pad",
        _ => "Gamepad",
    }
}

fn draw(menu: &JoinMenu, status: &str, ready: bool) -> bool {
    let mut columns = 0;
    let mut rows = 0;
    video::console_get_metrics(&mut columns, &mut rows);
    let cards_per_row = if columns >= 69 { 4 } else { 2 };
    let lines = if cards_per_row == 4 { 19 } else { 24 };
    if columns < 36 || rows < lines {
        return false;
    }
    let mut screen = String::with_capacity(680);
    if write!(
        screen,
        "\x1b[0m\n  \x1b[36;1mCONTROLLER LOBBY\x1b[0m\n  {}\n\n",
        if ready {
            "Roster ready."
        } else {
            "Join with L + R, 1 + 2, or SL + SR."
        }
    )
    .is_err()
    {
        return false;
    }

    for (group, slots) in menu.slots.chunks(cards_per_row).enumerate() {
        for line in 0..4 {
            for (column, player) in slots.iter().enumerate() {
                let (color, label) =
                    player.map_or(("44;37", "Open slot"), |p| ("46;30", kind_name(p.kind)));
                let number = group * cards_per_row + column + 1;
                let result = match line {
                    1 => write!(screen, "  \x1b[{color}m   PLAYER {number}    \x1b[0m"),
                    2 => write!(screen, "  \x1b[{color}m  {label:^11}  \x1b[0m"),
                    _ => write!(screen, "  \x1b[{color}m               \x1b[0m"),
                };
                if result.is_err() {
                    return false;
                }
            }
            screen.push('\n');
        }
        screen.push('\n');
    }

    let footer = if ready {
        ""
    } else {
        "  Ready: Start / Plus / Joy-Con SL\n  Leave: B / Joy-Con SR\n  Back: Home or B with no players\n\n  Up: Find Wii Remotes\n  Down: Find Bluetooth pads\n"
    };
    screen.push_str(footer);
    if write!(screen, "\n  {status}\n").is_err() {
        return false;
    }
    video::console_clear();
    video::console_write(screen.as_bytes()) == Ok(screen.len())
}

pub(crate) fn run(logger: &mut ProbeLogger) -> bool {
    let mut manager = ControllerManager::new();
    manager.init();
    let init = manager.enable_bluetooth_hid();
    logger.note_i32("Controller lobby Bluetooth init", init);

    let mut menu = JoinMenu::default();
    let mut last_draw = None;
    let mut first_search = !cfg!(feature = "dolphin-automation");
    let mut requested_search = None;
    let mut search_mode = Action::None;
    let mut message = None;
    let mut result = true;

    let ready = loop {
        let snapshot = manager.scan();
        let controllers = snapshot.controllers().iter().filter_map(|state| {
            snapshot
                .controller_id(state.source)
                .filter(|_| state.connected)
                .map(|id| (id, *state))
        });
        let previous = menu.slots;
        let action = menu.update(controllers);
        for (index, (old, new)) in previous.iter().zip(&menu.slots).enumerate() {
            if old != new {
                logger.note(&format!(
                    "Lobby player {} {}",
                    index + 1,
                    new.map_or("left", |player| kind_name(player.kind))
                ));
            }
        }

        if matches!(action, Action::Ready | Action::Back) {
            break action == Action::Ready;
        }

        let diagnostic = manager.bluetooth_diagnostics();
        let has_wii_remote = snapshot.controllers().iter().any(|state| {
            state.connected
                && matches!(
                    state.source,
                    ogc_controller::ControllerSource::WiiBluetooth(_)
                )
        });
        if diagnostic.stage == HostStage::Ready && first_search {
            first_search = false;
            if !has_wii_remote {
                requested_search = Some(Action::FindRemotes);
            }
        }
        if matches!(action, Action::FindRemotes | Action::FindPads) {
            message = None;
            if diagnostic.searching && action == search_mode {
                requested_search = None;
            } else if action == Action::FindRemotes && has_wii_remote {
                message = Some("Wii Remote search would disconnect remotes.");
                requested_search = None;
            } else {
                requested_search = Some(action);
            }
        }
        if diagnostic.searching && requested_search.is_some_and(|request| request != search_mode) {
            let rc = wpad::stop_search();
            if rc != 0 {
                logger.note_i32("Controller lobby stop search", rc);
                message = Some("Could not stop search.");
                requested_search = None;
            }
        } else if diagnostic.stage == HostStage::Ready
            && !diagnostic.searching
            && let Some(request) = requested_search.take()
        {
            if request == Action::FindRemotes && has_wii_remote {
                message = Some("Wii Remote search would disconnect remotes.");
            } else {
                let rc = match request {
                    Action::FindRemotes => wpad::start_pairing(),
                    _ => wpad::search_bluetooth_hid(),
                };
                logger.note_i32("Controller lobby search submission", rc);
                if rc == 0 {
                    search_mode = request;
                    message = None;
                } else {
                    message = Some("Could not start search.");
                }
            }
        }

        let status = if init != 0 || diagnostic.stage == HostStage::Failed {
            "Bluetooth unavailable. Wired pads can join."
        } else if let Some(message) = message {
            message
        } else if diagnostic.searching {
            match search_mode {
                Action::FindRemotes => "Wii Remote search: press the red SYNC button.",
                _ => "Bluetooth search: start pairing on the pad.",
            }
        } else if diagnostic.stage == HostStage::Ready {
            "Bluetooth ready. Up or Down to search."
        } else {
            "Starting Bluetooth..."
        };
        if last_draw != Some((menu.slots, status)) {
            if !draw(&menu, status, false) {
                logger.record("Controller lobby draws the roster", false);
                result = false;
                break false;
            }
            if cfg!(feature = "dolphin-automation")
                && (last_draw.is_none() || previous != menu.slots)
            {
                logger.display().capture_page();
            }
            last_draw = Some((menu.slots, status));
        }
        service_power_shutdown();
        logger.display().wait_vsync();
    };

    if ready {
        let count = menu.slots.iter().flatten().count();
        let status = format!("{count} player(s) ready");
        result &= draw(&menu, &status, true);
        logger.display().capture_page();
        logger.record("A joined controller confirms a nonempty roster", count > 0);
    } else {
        logger.note("Controller lobby closed");
    }

    if init == 0 {
        result &= crate::input_probe::controller_cleanup::shutdown_controller_manager(
            logger,
            &mut manager,
            false,
        );
    }
    logger.record(
        "Controller lobby completes",
        result && (!cfg!(feature = "dolphin-automation") || ready),
    );
    result
}
