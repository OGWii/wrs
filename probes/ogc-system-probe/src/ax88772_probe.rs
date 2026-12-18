use crate::probe_support::ProbeLogger;
use ogc_usb as usb;

pub(crate) fn run(log: &mut ProbeLogger) {
    log.enable_page_reports();
    log.enable_activity_indicator();
    log.report_step("Inspect VEN host");
    log.section("AX88772 V5 discovery only");
    let mut entries = [usb::UsbDeviceEntry::default(); 32];
    // This standalone probe has no other task starting or stopping USB.
    if let Some(result) = usb::cached_v5_vendor_list_if_detected(&mut entries) {
        log.note("Reuse the existing vendor host");
        inspect(log, &entries, result);
        return;
    }
    log.report_step("Initialize VEN");
    let rc = usb::initialize_vendor();
    log.note_i32("VEN init", rc);
    if rc != usb::USB_OK {
        log.record("VEN initialization", false);
        return;
    }
    log.report_step("Read vendor list");
    let snapshot = usb::cached_v5_vendor_list_if_detected(&mut entries);
    log.record("VEN detected", snapshot.is_some());
    if let Some(result) = snapshot {
        inspect(log, &entries, result);
    }
    log.report_step("Stop VEN");
    let mut rc = usb::deinitialize_vendor();
    for _ in 0..128 {
        if rc != ogc_ipc::IPC_EQUEUEFULL {
            break;
        }
        ogc_lwp::yield_now();
        rc = usb::deinitialize_vendor();
    }
    log.note_i32("VEN shutdown", rc);
    log.record("VEN shutdown complete", rc == usb::USB_OK);
}

fn inspect(log: &mut ProbeLogger, entries: &[usb::UsbDeviceEntry], result: Result<usize, i32>) {
    let count = match result {
        Ok(count) => count,
        Err(e) => {
            log.note_i32("list error", e);
            log.record("vendor list", false);
            return;
        }
    };
    log.note_u32("device count", count as u32);
    let mut found = false;
    for entry in entries.iter().take(count) {
        let id = entry.device_id;
        log.note_i32("device", id);
        log.note_hex32("VID PID", u32::from(entry.vid) << 16 | u32::from(entry.pid));
        if !ogc_asix::is_candidate(entry.vid, entry.pid) {
            continue;
        }
        found = true;
        // V5 reads descriptors by device ID. Avoid open, which can resume a device.
        if id >= -1 {
            log.record("V5 device ID", false);
            continue;
        }
        log.report_step("Read candidate descriptors");
        match usb::descriptors(id) {
            Ok(mut d) => {
                log.note_hex32("bcdDevice", d.bcd_device.into());
                log.note_u32("configurations", d.b_num_configurations.into());
                log.record(
                    "device descriptor matches list",
                    d.b_length == 18
                        && d.b_descriptor_type == 1
                        && d.id_vendor == entry.vid
                        && d.id_product == entry.pid
                        && d.b_num_configurations > 0,
                );
                // SAFETY: descriptors returned a unique SDK tree. Read its arrays
                // while live and release it once after the final access.
                unsafe {
                    let pair = endpoints(log, &d);
                    log.record("one bulk pair on the reported interface", pair);
                    usb::free_descriptors(&mut d);
                }
            }
            Err(e) => {
                log.note_i32("descriptor error", e.raw());
                log.record("device descriptor", false);
            }
        }
    }
    #[cfg(feature = "agent-report")]
    log.record("AX88772 candidate present", found);
    #[cfg(not(feature = "agent-report"))]
    {
        log.record("VEN list read", true);
        log.note(if found {
            "AX88772 candidate found. Ethernet traffic not tested."
        } else {
            "No AX88772 candidate. Expected without an adapter."
        });
    }
}

/// # Safety
/// The caller must hold a live SDK descriptor tree with its original counts.
unsafe fn endpoints(log: &mut ProbeLogger, d: &usb::UsbDevDesc) -> bool {
    if d.b_num_configurations != 1 || d.configurations.is_null() {
        return false;
    }
    // SAFETY: one configuration exists under the caller's tree contract.
    let config = unsafe { *d.configurations };
    if config.b_num_interfaces != 1 || config.interfaces.is_null() {
        return false;
    }
    // SAFETY: the V5 decoder allocates one reported interface.
    let interface = unsafe { *config.interfaces };
    log.note_u32("interface", interface.b_interface_number.into());
    log.note_u32("alternate", interface.b_alternate_setting.into());
    if interface.endpoints.is_null() {
        return false;
    }
    let mut bulk = [0u16; 2];
    for i in 0..usize::from(interface.b_num_endpoints) {
        // SAFETY: the SDK allocated the endpoint array for this count.
        let ep = unsafe { *interface.endpoints.add(i) };
        let addr = ep.b_endpoint_address;
        log.note_hex32("endpoint", addr.into());
        log.note_hex32("attributes", ep.bm_attributes.into());
        log.note_u32("maximum packet", ep.w_max_packet_size.into());
        log.note_u32("interval", ep.b_interval.into());
        if ep.bm_attributes & 3 == 2 {
            if addr & 0x70 != 0
                || addr & 15 == 0
                || !matches!(ep.w_max_packet_size, 8 | 16 | 32 | 64 | 512)
            {
                return false;
            }
            bulk[usize::from(addr >> 7)] += 1;
        }
    }
    bulk == [1, 1]
}
