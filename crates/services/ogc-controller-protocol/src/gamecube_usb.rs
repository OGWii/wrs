//! Reports from the Nintendo Wii U GameCube USB adapter.
use crate::{Axes, Buttons, ControllerConnection, hid::HidError};

/// One decoded port from the Nintendo Wii U GameCube USB adapter report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UsbGameCubePortReport {
    pub connected: bool,
    pub connection: ControllerConnection,
    pub buttons: Buttons,
    pub axes: Axes,
}

/// Decode the adapter's report ID plus four nine-byte port records.
///
/// The byte offsets and connection flags match Nintendont's 057e:0337
/// controller configuration and PADReadGC implementation.
pub fn decode_usb_gamecube_adapter_report(
    bytes: &[u8],
) -> Result<[UsbGameCubePortReport; 4], HidError> {
    if bytes.len() != 37 {
        return Err(HidError::ReportLength);
    }
    if bytes[0] != 0x21 {
        return Err(HidError::InvalidReportId);
    }
    let mut ports = [UsbGameCubePortReport {
        connected: false,
        connection: ControllerConnection::Unknown,
        buttons: Buttons::empty(),
        axes: Axes::default(),
    }; 4];
    for (port, decoded) in ports.iter_mut().enumerate() {
        let offset = 1 + port * 9;
        let status = bytes[offset];
        decoded.connection = if status & 0x10 != 0 {
            ControllerConnection::Wired
        } else if status & 0x22 == 0x22 {
            ControllerConnection::Wireless
        } else {
            ControllerConnection::Unknown
        };
        decoded.connected = decoded.connection != ControllerConnection::Unknown;
        if !decoded.connected {
            continue;
        }
        let controls = bytes[offset + 2];
        let dpad = bytes[offset + 1];
        let mut buttons = Buttons::empty();
        for (mask, button) in [
            (0x01, Buttons::A),
            (0x02, Buttons::B),
            (0x04, Buttons::X),
            (0x08, Buttons::Y),
            (0x10, Buttons::LEFT),
            (0x20, Buttons::RIGHT),
            (0x40, Buttons::DOWN),
            (0x80, Buttons::UP),
        ] {
            if dpad & mask != 0 {
                buttons.insert(button);
            }
        }
        for (mask, button) in [
            (0x02, Buttons::Z),
            (0x08, Buttons::L),
            (0x04, Buttons::R),
            (0x01, Buttons::START),
        ] {
            if controls & mask != 0 {
                buttons.insert(button);
            }
        }
        decoded.buttons = buttons;
        decoded.axes = Axes {
            left_x: (bytes[offset + 3] as i16 - 128) * 256,
            left_y: (bytes[offset + 4] as i16 - 128) * 256,
            right_x: (bytes[offset + 5] as i16 - 128) * 256,
            right_y: (bytes[offset + 6] as i16 - 128) * 256,
            left_trigger: bytes[offset + 7],
            right_trigger: bytes[offset + 8],
        }
        .clamp_normalized();
    }
    Ok(ports)
}
