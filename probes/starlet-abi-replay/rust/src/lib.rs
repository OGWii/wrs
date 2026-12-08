#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]

use ogc_controller_protocol::gamecube_usb::decode_usb_gamecube_adapter_report;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// C ABI used only by the linked synthetic probe.
///
/// # Safety
/// If non-null and length is 37, `bytes` must point to 37 readable bytes
/// which remain unchanged through the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn probe_connected_ports(bytes: *const u8, length: u32) -> i32 {
    if bytes.is_null() || length != 37 {
        return -1;
    }
    // The C caller bounds the byte offset before walking its static input.
    let bytes = unsafe { core::slice::from_raw_parts(bytes, length as usize) };
    match decode_usb_gamecube_adapter_report(bytes) {
        Ok(ports) => ports
            .iter()
            .enumerate()
            .fold(0, |mask, (i, port)| mask | (i32::from(port.connected) << i)),
        Err(_) => -1,
    }
}
