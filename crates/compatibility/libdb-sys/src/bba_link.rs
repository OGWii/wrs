//! Link observation only. Admission and EXI ownership stay with the caller.
const LINK_STATUS: u32 = 0x31;
const LINK_DETECTED: u8 = 0x03;
const LINK_NEGOTIATED: u8 = 0x04;
const LINK_MODE: u8 = 0xf0;

pub(super) fn link_state<E>(read: impl FnOnce(u32) -> Result<u8, E>) -> Result<bool, E> {
    let status = read(LINK_STATUS)?;
    // The stock query considers a negotiated result down until it has a mode.
    Ok(status & LINK_DETECTED != 0 && (status & LINK_NEGOTIATED == 0 || status & LINK_MODE != 0))
}
