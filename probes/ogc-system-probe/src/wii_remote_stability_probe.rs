//! Long-running Wii Remote stability check through the production input path.
use crate::controller::ControllerManager;
#[cfg(any(test, not(feature = "dolphin-automation")))]
use crate::controller::{ControllerKind, ControllerSource, ControllerState};
use crate::probe_support::ProbeLogger;
#[cfg(not(feature = "dolphin-automation"))]
use alloc::format;
use ogc_system as system;

#[cfg(any(test, not(feature = "dolphin-automation")))]
const PAIRING_WINDOW_SECONDS: u64 = 90;
#[cfg(any(test, not(feature = "dolphin-automation")))]
const HOLD_WINDOW_SECONDS: u64 = 180;
#[cfg(any(test, not(feature = "dolphin-automation")))]
const STATUS_INTERVAL_SECONDS: u64 = 15;
const TICKS_PER_SECOND: u64 = 60_750_000;

#[cfg(any(test, not(feature = "dolphin-automation")))]
#[derive(Default)]
struct StabilityCounts {
    scans: u32,
    connected_scans: u32,
    missing_scans: u32,
    disconnects: u32,
    reconnects: u32,
    button_presses: u32,
    button_releases: u32,
    saw_remote: bool,
    was_connected: bool,
    last_kind: Option<ControllerKind>,
}

#[cfg(any(test, not(feature = "dolphin-automation")))]
impl StabilityCounts {
    fn observe(&mut self, remote: Option<ControllerState>) {
        self.scans = self.scans.saturating_add(1);
        let connected = remote.is_some_and(|state| state.connected);
        if let Some(state) = remote.filter(|state| state.connected) {
            self.connected_scans = self.connected_scans.saturating_add(1);
            self.saw_remote = true;
            self.last_kind = Some(state.kind);
            if !state.buttons_down.is_empty() {
                self.button_presses = self.button_presses.saturating_add(1);
            }
            if !state.buttons_up.is_empty() {
                self.button_releases = self.button_releases.saturating_add(1);
            }
        } else {
            self.missing_scans = self.missing_scans.saturating_add(1);
        }
        if self.was_connected && !connected {
            self.disconnects = self.disconnects.saturating_add(1);
        } else if !self.was_connected && connected && self.scans > 1 {
            self.reconnects = self.reconnects.saturating_add(1);
        }
        self.was_connected = connected;
    }

    fn has_input_cycle(&self) -> bool {
        self.button_presses > 0 && self.button_releases > 0
    }
}

#[cfg(feature = "dolphin-automation")]
pub fn run(logger: &mut ProbeLogger) {
    use wpad_sys as wpad;
    logger.section("EMULATED WII REMOTE RECONNECT");
    let mut manager = ControllerManager::new();
    manager.init();
    let init = manager.enable_wpad();
    let format = wpad::set_data_format(wpad::WPAD_CHAN_0, wpad::WPAD_FMT_BTNS_ACC_IR);
    logger.record(
        "WPAD start and preconnection IR format",
        init == 0 && format == 0,
    );

    // One static writable slot stays valid for the entire guest. Never re-register it.
    static mut SLOT: core::mem::MaybeUninit<wpad::WpadData> = core::mem::MaybeUninit::uninit();
    let ptr = core::ptr::addr_of_mut!(SLOT).cast::<wpad::WpadData>();
    // SAFETY: the aligned static slot outlives every scan and both transitions.
    let registered = unsafe { wpad::set_event_bufs(wpad::WPAD_CHAN_0, ptr, 1) };
    logger.record("Register one live caller event slot", registered == 0);
    if registered != 0 {
        finish_bluetooth(logger, &mut manager);
        return;
    }
    // SAFETY: registration initialized the slot. Sample only after the application
    // thread has returned from a scan; the adapter worker does not write WPAD data.
    let last = || unsafe { ((*ptr).btns_h, (*ptr).ir.valid, (*ptr).ir.x as i32) };

    fn wait_until(
        manager: &mut ControllerManager,
        mut ready: impl FnMut(ogc_bt_sync::HostDiagnostics, crate::controller::RawInputFrame) -> bool,
    ) -> bool {
        let deadline = system::time().saturating_add(9 * TICKS_PER_SECOND);
        while system::time() < deadline {
            let frame = manager.scan_with_raw();
            if ready(manager.bluetooth_diagnostics(), frame) {
                return true;
            }
            crate::probe_support::wait_vsync();
        }
        false
    }

    fn pointer(frame: &crate::controller::RawInputFrame) -> Option<i32> {
        frame.wpad_data[0].as_ref().and_then(|data| {
            (data.err == wpad::WPAD_ERR_NONE
                && data.ir.valid != 0
                && data.data_present & wpad::WPAD_DATA_IR != 0)
                .then_some(data.ir.x as i32)
        })
    }

    system::report(format_args!("SDK_WPAD_RECONNECT aim cycle=0\n"));
    let initial = wait_until(&mut manager, |_, frame| pointer(&frame).is_some());
    logger.record("Initially connected Remote provides IR", initial);
    system::report(format_args!(
        "SDK_WPAD_RECONNECT initial_ir={}\n",
        u8::from(initial)
    ));
    if !initial {
        finish_bluetooth(logger, &mut manager);
        return;
    }
    logger.record(
        "Preconnect caller registration received native IR",
        last().1 != 0,
    );
    for cycle in 1..=2 {
        let before = manager.bluetooth_diagnostics();
        let request = wpad::disconnect(wpad::WPAD_CHAN_0);
        let disconnected = request == 0
            && wait_until(&mut manager, |diag, frame| {
                // WPAD_Data returns a record even for a valid empty channel.
                // Assert the normalized controller has gone and its IR is invalid.
                diag.disconnects > before.disconnects
                    && pointer(&frame).is_none()
                    && !frame.snapshot.controllers().iter().any(|state| {
                        state.source == crate::controller::ControllerSource::WiiBluetooth(0)
                            && state.connected
                    })
            });
        logger.record(
            "WPAD disconnect removes the IR/controller sample",
            disconnected,
        );
        system::report(format_args!(
            "SDK_WPAD_RECONNECT disconnected cycle={cycle} ok={} request={request} hci_disconnects={}\n",
            u8::from(disconnected),
            manager
                .bluetooth_diagnostics()
                .disconnects
                .saturating_sub(before.disconnects),
        ));
        if !disconnected {
            break;
        }

        let mut data = wpad::WpadData::default();
        // SAFETY: data is valid and writable for this synchronous call.
        let empty = unsafe { wpad::read_event(wpad::WPAD_CHAN_0, &mut data) };
        logger.note_i32("Native channel after disconnect", empty);
        logger.note_u32(
            "HCI disconnects delta",
            manager
                .bluetooth_diagnostics()
                .disconnects
                .saturating_sub(before.disconnects),
        );
        let absent = empty == wpad::WPAD_ERR_NO_CONTROLLER as i32;
        logger.record("Native WPAD entry reports no controller", absent);
        if !absent {
            break;
        }
        let saved = last();
        let mut initial_x = None;
        let reconnected = wait_until(&mut manager, |diag, frame| {
            if diag.connections > before.connections
                && let Some(x) = pointer(&frame)
            {
                initial_x = Some(x);
                return true;
            }
            false
        });
        logger.record(
            "New HCI connection restores the Remote's IR reports",
            reconnected,
        );
        system::report(format_args!(
            "SDK_WPAD_RECONNECT linked cycle={cycle} ok={} x={}\n",
            u8::from(reconnected),
            initial_x.unwrap_or(-1),
        ));
        let Some(initial_x) = initial_x else { break };

        logger.note_u32(
            "HCI connections delta",
            manager
                .bluetooth_diagnostics()
                .connections
                .saturating_sub(before.connections),
        );
        let mut overwritten = last() != saved;
        let mut changed_a = false;
        let mut pressed = false;
        let mut released = false;
        let mut moved = false;
        let controls = wait_until(&mut manager, |_, frame| {
            let current = last();
            overwritten |= current != saved;
            changed_a |= (current.0 ^ saved.0) & wpad::WPAD_BUTTON_A != 0;
            pressed |= frame.wpad_buttons_down[0] & wpad::WPAD_BUTTON_A != 0;
            released |= pressed && frame.wpad_buttons_up[0] & wpad::WPAD_BUTTON_A != 0;
            moved |= pointer(&frame).is_some_and(|x| x.abs_diff(initial_x) > 100);
            pressed && released && moved
        });
        logger.record(
            "Reconnected Remote moves pointer and delivers A press/release",
            controls,
        );
        system::report(format_args!(
            "SDK_WPAD_RECONNECT controls cycle={cycle} ok={} moved={} pressed={} released={}\n",
            u8::from(controls),
            u8::from(moved),
            u8::from(pressed),
            u8::from(released),
        ));
        if controls {
            logger.note_u32("Old caller buffer A changed", changed_a as u32);
            logger.record("Disconnect retires old caller registration", !overwritten);
        }
        if !controls {
            break;
        }
    }
    finish_bluetooth(logger, &mut manager);
}

/// Check Remote discovery, continuous connection, and physical button input.
/// The probe does not erase saved pairing data or request a disconnect.
#[cfg(not(feature = "dolphin-automation"))]
pub fn run(logger: &mut ProbeLogger) {
    logger.section("WII REMOTE CONNECTION HOLD TEST");
    logger.enable_activity_indicator();
    logger.note("Use one Wii Remote. Pair it with SYNC or 1+2 if needed.");
    logger.note("Keep the Remote powered on. Press and release any button every 15 seconds.");
    logger.note("A real Wii run is required for hardware acceptance; Dolphin is diagnostic only.");

    let hardware = system::hardware_proof();
    logger.note(&format!(
        "Hollywood revision=0x{:08x} (hardware identity does not detect Dolphin)",
        hardware.hollywood_revision
    ));

    let mut manager = ControllerManager::new();
    manager.init();
    let init = manager.enable_wpad();
    logger.note_i32("WPAD start result", init);
    logger.record("WPAD start request accepted", init == 0);
    if init != 0 {
        return;
    }

    let pair_deadline = system::time().saturating_add(PAIRING_WINDOW_SECONDS * TICKS_PER_SECOND);
    let mut found = false;
    while system::time() < pair_deadline {
        let snapshot = manager.scan();
        found = snapshot.controllers().iter().any(is_wii_remote);
        if found {
            break;
        }
        crate::probe_support::wait_vsync();
    }
    logger.record("Wii Remote discovered on WPAD", found);
    if !found {
        finish_bluetooth(logger, &mut manager);
        return;
    }

    logger.note("Remote found. Hold test started; keep pressing and releasing a button.");
    let start = system::time();
    let deadline = start.saturating_add(HOLD_WINDOW_SECONDS * TICKS_PER_SECOND);
    let mut next_status = start;
    let mut counts = StabilityCounts::default();
    while system::time() < deadline {
        let snapshot = manager.scan();
        let remote = snapshot.controllers().iter().copied().find(is_wii_remote);
        counts.observe(remote);
        let now = system::time();
        if now >= next_status {
            let elapsed = now.saturating_sub(start) / TICKS_PER_SECOND;
            logger.note(&format!(
                "hold={}s connected_scans={} missing_scans={} disconnects={} reconnects={} button_edges={}/{}",
                elapsed,
                counts.connected_scans,
                counts.missing_scans,
                counts.disconnects,
                counts.reconnects,
                counts.button_presses,
                counts.button_releases
            ));
            next_status = now.saturating_add(STATUS_INTERVAL_SECONDS * TICKS_PER_SECOND);
        }
        crate::probe_support::wait_vsync();
    }

    logger.record(
        "Wii Remote remained present in every hold-test scan",
        counts.missing_scans == 0,
    );
    logger.record(
        "Wii Remote delivered button press and release events",
        counts.has_input_cycle(),
    );
    logger.record(
        "Wii Remote had no disconnect during hold test",
        counts.disconnects == 0,
    );
    let diagnostics = manager.bluetooth_diagnostics();
    logger.record(
        "Bluetooth host remained ready without a terminal error",
        diagnostics.stage == ogc_bt_sync::HostStage::Ready && diagnostics.failure.is_none(),
    );
    logger.note(&format!(
        "final scans={} connected={} missing={} disconnects={} reconnects={} presses={} releases={} kind={:?}",
        counts.scans,
        counts.connected_scans,
        counts.missing_scans,
        counts.disconnects,
        counts.reconnects,
        counts.button_presses,
        counts.button_releases,
        counts.last_kind
    ));
    logger.note("Dolphin results do not certify a physical Wii Remote connection.");
    finish_bluetooth(logger, &mut manager);
}

#[cfg(any(test, not(feature = "dolphin-automation")))]
fn is_wii_remote(state: &ControllerState) -> bool {
    matches!(state.source, ControllerSource::WiiBluetooth(_))
        && matches!(
            state.kind,
            ControllerKind::WiiRemote | ControllerKind::WiiClassic | ControllerKind::WiiUPro
        )
}

fn finish_bluetooth(logger: &mut ProbeLogger, manager: &mut ControllerManager) {
    let result = manager.shutdown_bluetooth();
    logger.note_i32("WPAD shutdown result", result);
    logger.record("WPAD shutdown request accepted", result == 0);
    let deadline = system::time().saturating_add(6 * TICKS_PER_SECOND);
    let mut controllers_seen_during_shutdown = false;
    while !manager.bluetooth_shutdown_complete() && system::time() < deadline {
        let snapshot = manager.scan();
        controllers_seen_during_shutdown |= !snapshot.controllers().is_empty();
        crate::probe_support::wait_vsync();
    }
    logger.note(if controllers_seen_during_shutdown {
        "controller state remained visible during adapter shutdown"
    } else {
        "no controller state remained visible during adapter shutdown"
    });
    logger.record(
        "Bluetooth shutdown completed",
        manager.bluetooth_shutdown_complete(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::Buttons;

    fn state(
        source: ControllerSource,
        kind: ControllerKind,
        down: Buttons,
        up: Buttons,
    ) -> ControllerState {
        ControllerState {
            source,
            kind,
            connected: true,
            buttons: Buttons::empty(),
            buttons_down: down,
            buttons_up: up,
            axes: Default::default(),
        }
    }

    #[test]
    fn acceptance_counts_disconnect_and_requires_button_edges() {
        let mut counts = StabilityCounts::default();
        counts.observe(Some(state(
            ControllerSource::WiiBluetooth(0),
            ControllerKind::WiiRemote,
            Buttons::A,
            Buttons::empty(),
        )));
        counts.observe(Some(state(
            ControllerSource::WiiBluetooth(0),
            ControllerKind::WiiRemote,
            Buttons::empty(),
            Buttons::A,
        )));
        counts.observe(None);
        assert_eq!(counts.disconnects, 1);
        assert_eq!(counts.missing_scans, 1);
        assert!(counts.has_input_cycle());
    }

    #[test]
    fn a_classic_extension_on_wpad_is_a_wii_remote_connection() {
        assert!(is_wii_remote(&state(
            ControllerSource::WiiBluetooth(2),
            ControllerKind::WiiClassic,
            Buttons::empty(),
            Buttons::empty(),
        )));
        assert!(!is_wii_remote(&state(
            ControllerSource::BluetoothHid(2),
            ControllerKind::GenericBluetoothHid,
            Buttons::empty(),
            Buttons::empty(),
        )));
    }
}
