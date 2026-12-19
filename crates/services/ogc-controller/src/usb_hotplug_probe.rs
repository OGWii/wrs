//! Guard-only fake USB transport. Never creates an IOS descriptor or submits DMA.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsbHotplugProbeStage {
    InitialNeutral,
    Held,
    Detached,
    WaitingForLateReport,
    WaitingForClose,
    ReplugHeld,
    ReplugNeutral,
    ReplugPressed,
}

const DEVICE: usb::UsbDeviceEntry = usb::UsbDeviceEntry {
    device_id: 41,
    vid: 0x1209,
    pid: 0x0001,
    token: 1,
};
const SOURCE: ControllerSource = ControllerSource::UsbHid(0);

fn need(condition: bool, failure: &'static str) -> Result<(), &'static str> {
    condition.then_some(()).ok_or(failure)
}

fn sample(manager: &mut ControllerManager, entries: &[usb::UsbDeviceEntry]) {
    manager.publish_usb_discovery(entries);
    manager.usb.refresh(); // External-discovery branch only; no IOS.
}

fn open(manager: &mut ControllerManager, token: u32, buttons: Buttons) -> Result<(), &'static str> {
    let Some(UsbHotplugJob {
        slot,
        open: Some(UsbHotplugOpen { entry, .. }),
        ..
    }) = manager.take_usb_hotplug_job()
    else {
        return Err("no open job for eligible snapshot");
    };
    need(
        slot == 0 && entry.token == token,
        "wrong open identity/slot",
    )?;
    let mut device = UsbControllerDevice::empty(slot);
    device.device_id = entry.device_id;
    device.vid = entry.vid;
    device.pid = entry.pid;
    device.discovery_token = entry.token;
    device.fd = 40;
    device.connected = true;
    device.state.connected = true;
    device.state.buttons = buttons;
    // Test fixture owns the only outstanding job; no IOS operation ran.
    unsafe {
        manager.finish_usb_hotplug_job(UsbHotplugCompletion::opened(
            slot,
            UsbHotplugOpened {
                entry,
                device,
                error: None,
            },
        ))
    };
    Ok(())
}

fn snapshot(manager: &mut ControllerManager) -> ControllerSnapshot {
    manager.drain_usb_transitions();
    let mut result = ControllerSnapshot::empty();
    manager.collect_usb_snapshot(&mut result, &mut [false; MAX_CONTROLLERS]);
    result.take_resets(&mut manager.transitions);
    result
}

struct FakeCompletion<'a>(&'a UsbReportState);
impl Drop for FakeCompletion<'_> {
    fn drop(&mut self) {
        // Unlike real IOS, no device or callback owns this fabricated token.
        self.0.release();
    }
}

/// Exercise actual USB planner, retirement gates, and input transitions
/// against fabricated device lists and completions in the isolated test build.
pub fn run_usb_hotplug_probe(
    mut frame: impl FnMut(UsbHotplugProbeStage, &ControllerSnapshot) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    use UsbHotplugProbeStage::*;
    need(
        USB_BUS_OWNERSHIP.owner() == 0 && usb_report_slots_idle(0),
        "live USB owns test slot",
    )?;
    let mut manager = ControllerManager::new();
    // The fake's lifetime is this stack; every fabricated job returns before
    // exit, and no real handle exists to retire when the manager drops.
    unsafe { manager.use_external_usb_hotplug_worker() };
    manager.usb.enabled = true;
    sample(&mut manager, &[DEVICE]);
    open(&mut manager, DEVICE.token, Buttons::empty())?;
    let initial = snapshot(&mut manager);
    let initial_id = initial
        .controller_id(SOURCE)
        .ok_or("first USB identity missing")?;
    frame(InitialNeutral, &initial)?;

    manager.usb.devices[0].state.buttons = Buttons::DOWN;
    frame(Held, &snapshot(&mut manager))?;
    let report = &USB_READ_SLOTS[0].completion;
    need(report.start(), "could not reserve synthetic report storage")?;
    let _report = FakeCompletion(report);

    sample(&mut manager, &[]);
    let detached = snapshot(&mut manager);
    need(
        detached.controller_id(SOURCE).is_none(),
        "detached controller still seen",
    )?;
    need(
        detached.resets().any(|reset| {
            reset.id == initial_id
                && reset.reason == ResetReason::Disconnected
                && reset.state.buttons_up.contains(Buttons::DOWN)
        }),
        "detached controller failed to release hold",
    )?;
    frame(Detached, &detached)?;

    // Replug while the old ID's accepted interrupt is still pending. Do not
    // publish another device list afterwards: this attempt must not be spent.
    sample(&mut manager, &[usb::UsbDeviceEntry { token: 2, ..DEVICE }]);
    need(
        manager.take_usb_hotplug_job().is_none(),
        "reused handle while old DMA was active",
    )?;
    frame(WaitingForLateReport, &snapshot(&mut manager))?;
    report.complete(8);
    need(
        report.take_result() == Some(8),
        "missing synthetic late completion",
    )?;
    report.release();

    let Some(UsbHotplugJob {
        slot: 0,
        open: None,
        close_fd: 40,
    }) = manager.take_usb_hotplug_job()
    else {
        return Err("no close job for the old handle after report retirement");
    };
    need(
        manager.take_usb_hotplug_job().is_none(),
        "second job while closing",
    )?;
    frame(WaitingForClose, &snapshot(&mut manager))?;
    // This is the completion of the fabricated close, not an IOS request.
    unsafe { manager.finish_usb_hotplug_job(UsbHotplugCompletion::closed(0, usb::USB_FAILED)) };
    need(
        manager.usb.devices[0].fd == 40
            && manager.usb.errors[0]
                .as_ref()
                .is_some_and(|error| error.cleanup_code == Some(usb::USB_FAILED)),
        "failed close lost the old handle or cleanup error",
    )?;
    let Some(UsbHotplugJob {
        slot: 0,
        open: None,
        close_fd: 40,
    }) = manager.take_usb_hotplug_job()
    else {
        return Err("failed close did not retry the old handle");
    };
    unsafe { manager.finish_usb_hotplug_job(UsbHotplugCompletion::closed(0, usb::USB_OK)) };

    open(&mut manager, 2, Buttons::DOWN)?;
    let replug = snapshot(&mut manager);
    let replug_id = replug
        .controller_id(SOURCE)
        .ok_or("replug USB identity missing")?;
    need(replug_id != initial_id, "replug kept stale identity")?;
    frame(ReplugHeld, &replug)?;
    manager.usb.devices[0].state.buttons = Buttons::empty();
    frame(ReplugNeutral, &snapshot(&mut manager))?;
    manager.usb.devices[0].state.buttons = Buttons::DOWN;
    frame(ReplugPressed, &snapshot(&mut manager))?;
    drop(_report);

    // A fresh enumeration while the first open is slow must not send
    // every retry to that same rejected candidate.
    let mut fair = ControllerManager::new();
    unsafe { fair.use_external_usb_hotplug_worker() };
    fair.usb.enabled = true;
    let other = usb::UsbDeviceEntry {
        device_id: 42,
        token: 3,
        ..DEVICE
    };
    sample(&mut fair, &[DEVICE, other]);
    let Some(UsbHotplugJob {
        slot,
        open: Some(UsbHotplugOpen { entry, .. }),
        ..
    }) = fair.take_usb_hotplug_job()
    else {
        return Err("missing first fairness job");
    };
    need(
        entry.device_id == DEVICE.device_id,
        "unexpected first fairness job",
    )?;
    sample(&mut fair, &[DEVICE, other]);
    unsafe {
        fair.finish_usb_hotplug_job(UsbHotplugCompletion::opened(
            slot,
            UsbHotplugOpened {
                entry,
                device: UsbControllerDevice::empty(slot),
                error: Some(usb_error(
                    slot,
                    "synthetic open",
                    InputFailure::UnsupportedReport,
                )),
            },
        ))
    };
    open(&mut fair, other.token, Buttons::empty())
}
