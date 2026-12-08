//! Bluetooth HIDP header fields used by controller reports.

pub const HIDP_HDR_TRANS_MASK: u8 = 0xf0;
pub const HIDP_HDR_PARAM_MASK: u8 = 0x0f;
pub const HIDP_TRANS_HANDSHAKE: u8 = 0x00;
pub const HIDP_TRANS_HIDCONTROL: u8 = 0x10;
pub const HIDP_TRANS_GETREPORT: u8 = 0x40;
pub const HIDP_TRANS_SETREPORT: u8 = 0x50;
pub const HIDP_TRANS_GETPROTOCOL: u8 = 0x60;
pub const HIDP_TRANS_SETPROTOCOL: u8 = 0x70;
pub const HIDP_TRANS_GETIDLE: u8 = 0x80;
pub const HIDP_TRANS_SETIDLE: u8 = 0x90;
pub const HIDP_TRANS_DATA: u8 = 0xa0;
pub const HIDP_TRANS_DATAC: u8 = 0xb0;
pub const HIDP_DATA_RTYPE_OTHER: u8 = 0x00;
pub const HIDP_DATA_RTYPE_INPUT: u8 = 0x01;
pub const HIDP_DATA_RTYPE_OUTPUT: u8 = 0x02;
pub const HIDP_DATA_RTYPE_FEATURE: u8 = 0x03;

/// Split the transaction, parameter, and body without requiring an HCI host.
pub fn split_packet(bytes: &[u8]) -> Option<(u8, u8, &[u8])> {
    let (&header, payload) = bytes.split_first()?;
    Some((
        header & HIDP_HDR_TRANS_MASK,
        header & HIDP_HDR_PARAM_MASK,
        payload,
    ))
}
