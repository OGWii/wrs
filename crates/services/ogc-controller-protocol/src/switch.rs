//! Shared Switch HID packet formats. All callers use these bytes.
use crate::hidp;

pub const SWITCH_HID_INPUT_SUBCOMMAND_ACK: u8 = 0x21;
pub const SWITCH_HID_INPUT_STANDARD: u8 = 0x30;
pub const SWITCH_HID_OUTPUT_SUBCOMMAND: u8 = 0x01;
pub const SWITCH_HID_OUTPUT_RUMBLE_ONLY: u8 = 0x10;
pub const SWITCH_SUBCMD_MANUAL_BT_PAIRING: u8 = 0x01;
pub const SWITCH_SUBCMD_DEVICE_INFO: u8 = 0x02;
pub const SWITCH_SUBCMD_SET_REPORT_MODE: u8 = 0x03;
pub const SWITCH_SUBCMD_LOW_POWER_MODE: u8 = 0x08;
pub const SWITCH_SUBCMD_SET_PLAYER_LIGHTS: u8 = 0x30;
pub const SWITCH_SUBCMD_ENABLE_IMU: u8 = 0x40;
pub const SWITCH_SUBCMD_ENABLE_RUMBLE: u8 = 0x48;
/// SPI layout and 12-bit stick packing follow the Linux driver at
/// <https://github.com/torvalds/linux/blob/master/drivers/hid/hid-nintendo.c>,
/// with reverse-engineering notes at
/// <https://github.com/dekuNukem/Nintendo_Switch_Reverse_Engineering/blob/master/spi_flash_notes.md>.
/// libogc has no Switch protocol C source; these are implementation references,
/// not Nintendo specifications.
pub const SWITCH_SUBCMD_SPI_FLASH_READ: u8 = 0x10;
pub const SWITCH_REPORT_MODE_STANDARD_FULL: u8 = 0x30;
pub const SWITCH_USER_CALIBRATION_ADDRESS: u32 = 0x8010;
pub const SWITCH_USER_CALIBRATION_LENGTH: u8 = 22;
pub const SWITCH_FACTORY_CALIBRATION_ADDRESS: u32 = 0x603d;
pub const SWITCH_FACTORY_CALIBRATION_LENGTH: u8 = 18;
const SWITCH_COLOR_ADDRESS: u32 = 0x6050;
const SWITCH_COLOR_LENGTH: u8 = 6;

/// RGB reported by a Nintendo controller, not an inferred retail color.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SwitchColors {
    pub body: [u8; 3],
    pub buttons: [u8; 3],
}

pub fn parse_switch_colors(data: &[u8]) -> Option<SwitchColors> {
    let data = spi_read_data(data, SWITCH_COLOR_ADDRESS, SWITCH_COLOR_LENGTH)?;
    (data != [0xff; 6]).then(|| SwitchColors {
        body: data[..3].try_into().unwrap(),
        buttons: data[3..].try_into().unwrap(),
    })
}

fn spi_read_data(data: &[u8], address: u32, length: u8) -> Option<&[u8]> {
    if data.get(..4)? != address.to_le_bytes() || data.get(4).copied()? != length {
        return None;
    }
    data.get(5..5 + usize::from(length))
}

// The device-info address is reversed relative to the HCI address.
pub fn switch_reports_colors(data: &[u8], kind: u8, mut peer: [u8; 6]) -> Option<bool> {
    peer.reverse();
    let data = data.get(..12)?;
    (data[2] == kind && data[4..10] == peer).then_some(data[11] == 1)
}

pub const SWITCH_USER_CALIBRATION_MAGIC: [u8; 2] = [0xb2, 0xa1];
pub const SWITCH_NEUTRAL_RUMBLE: [u8; 8] = [0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40];
pub const SWITCH_SUBCOMMAND_OUTPUT_BYTES: usize = 64;
pub const SWITCH_RUMBLE_OUTPUT_BYTES: usize = 10;
pub const SWITCH_HIDP_OUTPUT_HEADER: u8 = hidp::HIDP_TRANS_DATA | hidp::HIDP_DATA_RTYPE_OUTPUT;
pub const SWITCH_HIDP_INPUT_HEADER: u8 = hidp::HIDP_TRANS_DATA | hidp::HIDP_DATA_RTYPE_INPUT;

/// Parsed raw Switch standard input report fields.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SwitchStandardReport {
    pub report_id: u8,
    pub timer: u8,
    pub battery_connection: u8,
    pub right_buttons: u8,
    pub shared_buttons: u8,
    pub left_buttons: u8,
    pub left_stick_x: u16,
    pub left_stick_y: u16,
    pub right_stick_x: u16,
    pub right_stick_y: u16,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SwitchCalibrationSource {
    User,
    Factory,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SwitchAxisCalibration {
    pub min: u16,
    pub center: u16,
    pub max: u16,
}

impl SwitchAxisCalibration {
    fn new(center: u16, below: u16, above: u16) -> Option<Self> {
        let min = center.checked_sub(below)?;
        let max = center.checked_add(above)?;
        (min < center && center < max && max <= 4095).then_some(Self { min, center, max })
    }

    /// Map a raw 12-bit stick value to signed full-scale using its calibrated range.
    pub fn normalize(self, raw: u16) -> Option<i16> {
        if raw > 4095 || !(self.min < self.center && self.center < self.max) || self.max > 4095 {
            return None;
        }
        let (distance, span) = if raw >= self.center {
            (
                i32::from(raw - self.center),
                i32::from(self.max - self.center),
            )
        } else {
            (
                i32::from(raw) - i32::from(self.center),
                i32::from(self.center - self.min),
            )
        };
        let scaled = distance * i32::from(i16::MAX) / span;
        Some(scaled.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16)
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SwitchStickCalibration {
    pub x: SwitchAxisCalibration,
    pub y: SwitchAxisCalibration,
    pub source: SwitchCalibrationSource,
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SwitchCalibration {
    pub left: Option<SwitchStickCalibration>,
    pub right: Option<SwitchStickCalibration>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum SwitchSetupStep {
    DeviceInfo,
    ManualPair,
    BondHost,
    BondKey,
    BondCommit,
    #[cfg(feature = "joycon-record-readback-probe")]
    PairingRecordHeader(u8),
    #[cfg(feature = "joycon-record-readback-probe")]
    PairingRecordKey(u8),
    LowPower,
    ReportMode,
    UserCalibration,
    FactoryCalibration,
}

impl SwitchSetupStep {
    pub(crate) fn subcommand(self) -> u8 {
        match self {
            Self::DeviceInfo => SWITCH_SUBCMD_DEVICE_INFO,
            Self::ManualPair | Self::BondHost | Self::BondKey | Self::BondCommit => {
                SWITCH_SUBCMD_MANUAL_BT_PAIRING
            }
            Self::LowPower => SWITCH_SUBCMD_LOW_POWER_MODE,
            Self::ReportMode => SWITCH_SUBCMD_SET_REPORT_MODE,
            Self::UserCalibration | Self::FactoryCalibration => SWITCH_SUBCMD_SPI_FLASH_READ,
            #[cfg(feature = "joycon-record-readback-probe")]
            Self::PairingRecordHeader(_) | Self::PairingRecordKey(_) => {
                SWITCH_SUBCMD_SPI_FLASH_READ
            }
        }
    }
}

/// Error from the shared response-driven Switch setup sequence.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SwitchSetupError {
    AlreadyStarted,
    NotStarted,
    MalformedAck,
    NegativeAck,
    InvalidCalibration,
    RetryLimit,
}

/// Result after the shared setup engine accepts a controller report.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SwitchSetupProgress {
    /// Send this packet, then wait for its matching response.
    Send(SwitchOutputPacket),
    /// The controller returned valid calibration for all required sticks.
    Ready(SwitchCalibration),
    /// The report was valid HID input but did not match the pending subcommand.
    Ignored,
}

#[derive(Copy, Clone, Eq, PartialEq)]
struct SessionKey([u8; 16]);

impl core::fmt::Debug for SessionKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("[redacted]")
    }
}

impl SwitchSetupStep {
    fn bond_action(self) -> Option<u8> {
        match self {
            Self::BondHost => Some(1),
            Self::BondKey => Some(2),
            Self::BondCommit => Some(3),
            _ => None,
        }
    }
}

/// Redacted comparison of the newly paired host's record. No key or address is returned.
#[cfg(feature = "joycon-record-readback-probe")]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum PairingRecordReadback {
    Match,
    Reversed,
    Mismatch,
    NotFoundBeforeErased,
    InspectionLimit,
    InvalidLayout,
    Unavailable,
}

#[cfg(feature = "joycon-record-readback-probe")]
impl SwitchSetupStep {
    fn pairing_record_request(self) -> Option<(u32, u8)> {
        // Layout from spi_flash_notes.md. Read only a header until the active
        // host matches. Read only the 16-byte key field in that record.
        let (index, offset, length) = match self {
            Self::PairingRecordHeader(index) => (index, 0, 10),
            Self::PairingRecordKey(index) => (index, 10, 16),
            _ => return None,
        };
        Some((0x2000 + u32::from(index) * 0x26 + offset, length))
    }
}
#[cfg(feature = "joycon-record-readback-probe")]
const MAX_PAIRING_RECORD_HEADERS: u8 = 16;

/// Shared Switch initialization state. Bluetooth and USB transports use this
/// engine so ACK, SPI echo, and calibration rules stay the same.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SwitchSetupEngine {
    needs_left: bool,
    needs_right: bool,
    step: Option<SwitchSetupStep>,
    packet_counter: u8,
    retries: u8,
    calibration: Option<SwitchCalibration>,
    reports_colors: Option<bool>,
    legacy_joycon: Option<([u8; 6], [u8; 6])>,
    try_session_bond: bool,
    bond_fallback: bool,
    session_key: Option<SessionKey>,
    #[cfg(feature = "joycon-record-readback-probe")]
    inspect_pairing_record: bool,
    #[cfg(feature = "joycon-record-readback-probe")]
    pairing_record_readback: Option<PairingRecordReadback>,
}

impl SwitchSetupEngine {
    pub const fn new(needs_left: bool, needs_right: bool) -> Self {
        Self {
            needs_left,
            needs_right,
            step: None,
            packet_counter: 0,
            retries: 0,
            calibration: None,
            reports_colors: None,
            legacy_joycon: None,
            try_session_bond: false,
            bond_fallback: false,
            session_key: None,
            #[cfg(feature = "joycon-record-readback-probe")]
            inspect_pairing_record: false,
            #[cfg(feature = "joycon-record-readback-probe")]
            pairing_record_readback: None,
        }
    }

    pub const fn new_legacy_joycon(is_left: bool, host: [u8; 6], peer: [u8; 6]) -> Self {
        let mut setup = Self::new(is_left, !is_left);
        setup.legacy_joycon = Some((host, peer));
        setup
    }

    pub fn try_session_bond(&mut self) {
        self.try_session_bond = true;
    }

    pub fn bonding(&self) -> bool {
        self.step.and_then(SwitchSetupStep::bond_action).is_some()
    }

    pub fn take_session_key(&mut self) -> Option<[u8; 16]> {
        self.calibration()?;
        self.session_key.take().map(|key| key.0)
    }

    #[cfg(feature = "joycon-record-readback-probe")]
    pub fn enable_pairing_record_readback(&mut self) {
        self.inspect_pairing_record =
            self.needs_left && !self.needs_right && self.legacy_joycon.is_some();
    }

    #[cfg(feature = "joycon-record-readback-probe")]
    pub fn pairing_record_readback(&self) -> Option<PairingRecordReadback> {
        self.pairing_record_readback
    }

    #[cfg(feature = "joycon-record-readback-probe")]
    pub fn pairing_record_read_pending(&self) -> bool {
        self.step
            .and_then(SwitchSetupStep::pairing_record_request)
            .is_some()
    }

    #[cfg(feature = "joycon-record-readback-probe")]
    fn finish_pairing_record_read(
        &mut self,
        result: PairingRecordReadback,
    ) -> Result<SwitchOutputPacket, SwitchSetupError> {
        self.pairing_record_readback = Some(result);
        self.retries = 0;
        self.queue_step(SwitchSetupStep::ReportMode)
    }

    #[cfg(feature = "joycon-record-readback-probe")]
    fn receive_pairing_record(
        &mut self,
        step: SwitchSetupStep,
        ack: SwitchSubcommandAck<'_>,
        address: u32,
        length: u8,
    ) -> Result<SwitchSetupProgress, SwitchSetupError> {
        use PairingRecordReadback as ResultKind;
        if !ack.ack {
            return self
                .finish_pairing_record_read(ResultKind::Unavailable)
                .map(SwitchSetupProgress::Send);
        }
        // Ignore an out-of-order successful read of a different range.
        if ack
            .data
            .get(..4)
            .is_some_and(|echo| echo != address.to_le_bytes())
        {
            return Ok(SwitchSetupProgress::Ignored);
        }
        let Some(data) = spi_read_data(ack.data, address, length) else {
            return self
                .finish_pairing_record_read(ResultKind::InvalidLayout)
                .map(SwitchSetupProgress::Send);
        };
        let result = match step {
            SwitchSetupStep::PairingRecordHeader(index) => {
                let (mut host, _) = self.legacy_joycon.ok_or(SwitchSetupError::NotStarted)?;
                host.reverse(); // Record host address is big-endian; HCI is little-endian.
                if data == [0xff; 10] {
                    ResultKind::NotFoundBeforeErased
                } else if !matches!(data[0], 0x00 | 0x95) || data[1] != 0x22 {
                    ResultKind::InvalidLayout
                } else if data[0] == 0x95 && data[4..10] == host {
                    self.retries = 0;
                    return self
                        .queue_step(SwitchSetupStep::PairingRecordKey(index))
                        .map(SwitchSetupProgress::Send);
                } else if index + 1 < MAX_PAIRING_RECORD_HEADERS {
                    self.retries = 0;
                    return self
                        .queue_step(SwitchSetupStep::PairingRecordHeader(index + 1))
                        .map(SwitchSetupProgress::Send);
                } else {
                    ResultKind::InspectionLimit
                }
            }
            SwitchSetupStep::PairingRecordKey(_) => {
                let expected = self.session_key.ok_or(SwitchSetupError::NotStarted)?.0;
                if data == expected {
                    ResultKind::Match
                } else if data.iter().eq(expected.iter().rev()) {
                    ResultKind::Reversed
                } else {
                    ResultKind::Mismatch
                }
            }
            _ => return Err(SwitchSetupError::NotStarted),
        };
        self.finish_pairing_record_read(result)
            .map(SwitchSetupProgress::Send)
    }

    fn fallback_session_bond(&mut self) -> Result<SwitchOutputPacket, SwitchSetupError> {
        self.session_key = None;
        self.try_session_bond = false;
        self.bond_fallback = true;
        self.retries = 0;
        self.queue_step(SwitchSetupStep::ManualPair)
    }

    pub fn start(&mut self) -> Result<SwitchOutputPacket, SwitchSetupError> {
        if self.step.is_some() || self.calibration.is_some() {
            return Err(SwitchSetupError::AlreadyStarted);
        }
        let first = if self.legacy_joycon.is_some() {
            SwitchSetupStep::DeviceInfo
        } else {
            SwitchSetupStep::LowPower
        };
        self.queue_step(first)
    }

    /// Retransmit the pending request once after its transport deadline.
    pub fn retry(&mut self) -> Result<SwitchOutputPacket, SwitchSetupError> {
        let step = self.step.ok_or(SwitchSetupError::NotStarted)?;
        if self.retries >= 1 {
            #[cfg(feature = "joycon-record-readback-probe")]
            if step.pairing_record_request().is_some() {
                return self.finish_pairing_record_read(PairingRecordReadback::Unavailable);
            }
            if self.bonding() {
                return self.fallback_session_bond();
            }
            return Err(SwitchSetupError::RetryLimit);
        }
        self.retries += 1;
        self.queue_step(step)
    }

    pub const fn is_pending(&self) -> bool {
        self.step.is_some()
    }

    pub fn pending_subcommand(&self) -> Option<u8> {
        self.step.map(|step| step.subcommand())
    }

    pub const fn calibration(&self) -> Option<SwitchCalibration> {
        if self.step.is_none() {
            self.calibration
        } else {
            None
        }
    }

    /// Process one HID report. A wrong subcommand ACK is ignored while the
    /// current request stays pending. A matching NACK or malformed echo fails.
    pub fn receive(&mut self, report: &[u8]) -> Result<SwitchSetupProgress, SwitchSetupError> {
        let step = self.step.ok_or(SwitchSetupError::NotStarted)?;
        if report.first().copied() != Some(SWITCH_HID_INPUT_SUBCOMMAND_ACK) {
            return Ok(SwitchSetupProgress::Ignored);
        }
        let ack = parse_switch_subcommand_ack(report).ok_or(SwitchSetupError::MalformedAck)?;
        if ack.subcommand != step.subcommand() {
            return Ok(SwitchSetupProgress::Ignored);
        }
        #[cfg(feature = "joycon-record-readback-probe")]
        if let Some((address, length)) = step.pairing_record_request() {
            return self.receive_pairing_record(step, ack, address, length);
        }
        // Only a bond attempt can leave stale action echoes. An ordinary
        // legacy pairing reply has an opaque payload, not a required tag.
        if let Some(echo @ 1..=4) = ack.data.first().copied() {
            let stale = match step.bond_action() {
                Some(action) => echo != action,
                None => step == SwitchSetupStep::ManualPair && self.bond_fallback && echo != 4,
            };
            if stale {
                return Ok(SwitchSetupProgress::Ignored);
            }
        }
        if let Some(action) = step.bond_action() {
            if !ack.ack {
                return self.fallback_session_bond().map(SwitchSetupProgress::Send);
            }
            // A successful bond action must also include its echo.
            if ack.data.first() != Some(&action) {
                return Ok(SwitchSetupProgress::Ignored);
            }
            self.retries = 0;
            return match step {
                SwitchSetupStep::BondHost => {
                    let (_, peer) = self.legacy_joycon.ok_or(SwitchSetupError::NotStarted)?;
                    if ack.data.get(1..7) != Some(peer.as_slice()) {
                        self.fallback_session_bond()
                    } else {
                        self.queue_step(SwitchSetupStep::BondKey)
                    }
                }
                SwitchSetupStep::BondKey => {
                    if let Some(field) = ack.data.get(1..17) {
                        let mut key = [0; 16];
                        for (dst, src) in key.iter_mut().zip(field) {
                            *dst = *src ^ 0xaa;
                        }
                        if key == [0; 16] || key == [0xff; 16] {
                            self.fallback_session_bond()
                        } else {
                            self.session_key = Some(SessionKey(key));
                            self.queue_step(SwitchSetupStep::BondCommit)
                        }
                    } else {
                        self.fallback_session_bond()
                    }
                }
                SwitchSetupStep::BondCommit => {
                    #[cfg(feature = "joycon-record-readback-probe")]
                    if self.inspect_pairing_record {
                        return self
                            .queue_step(SwitchSetupStep::PairingRecordHeader(0))
                            .map(SwitchSetupProgress::Send);
                    }
                    self.queue_step(SwitchSetupStep::ReportMode)
                }
                _ => unreachable!(),
            }
            .map(SwitchSetupProgress::Send);
        }
        if !ack.ack {
            return Err(SwitchSetupError::NegativeAck);
        }
        let data = match step {
            SwitchSetupStep::UserCalibration | SwitchSetupStep::FactoryCalibration => {
                let (address, length) = if step == SwitchSetupStep::UserCalibration {
                    (
                        SWITCH_USER_CALIBRATION_ADDRESS,
                        SWITCH_USER_CALIBRATION_LENGTH,
                    )
                } else {
                    (
                        SWITCH_FACTORY_CALIBRATION_ADDRESS,
                        SWITCH_FACTORY_CALIBRATION_LENGTH,
                    )
                };
                spi_read_data(ack.data, address, length).ok_or(SwitchSetupError::MalformedAck)?
            }
            SwitchSetupStep::DeviceInfo
            | SwitchSetupStep::ManualPair
            | SwitchSetupStep::LowPower
            | SwitchSetupStep::ReportMode => ack.data,
            SwitchSetupStep::BondHost | SwitchSetupStep::BondKey | SwitchSetupStep::BondCommit => {
                unreachable!()
            }
            #[cfg(feature = "joycon-record-readback-probe")]
            SwitchSetupStep::PairingRecordHeader(_) | SwitchSetupStep::PairingRecordKey(_) => {
                unreachable!("handled by the diagnostic readback path")
            }
        };
        self.retries = 0;
        match step {
            SwitchSetupStep::DeviceInfo => {
                // Both halves return the same device-info structure, with
                // disjoint controller type IDs. This is a protocol check,
                // not a claim of authenticated identity.
                let expected_type = if self.needs_left { 1 } else { 2 };
                let (_, peer) = self.legacy_joycon.ok_or(SwitchSetupError::NotStarted)?;
                self.reports_colors = Some(
                    switch_reports_colors(data, expected_type, peer)
                        .ok_or(SwitchSetupError::MalformedAck)?,
                );
                self.queue_step(SwitchSetupStep::LowPower)
                    .map(SwitchSetupProgress::Send)
            }
            SwitchSetupStep::LowPower => self
                .queue_step(if self.try_session_bond {
                    SwitchSetupStep::BondHost
                } else if self.legacy_joycon.is_some() {
                    SwitchSetupStep::ManualPair
                } else {
                    SwitchSetupStep::ReportMode
                })
                .map(SwitchSetupProgress::Send),
            SwitchSetupStep::ManualPair => self
                .queue_step(SwitchSetupStep::ReportMode)
                .map(SwitchSetupProgress::Send),
            SwitchSetupStep::ReportMode => self
                .queue_step(SwitchSetupStep::UserCalibration)
                .map(SwitchSetupProgress::Send),
            SwitchSetupStep::UserCalibration => {
                let calibration =
                    parse_user_switch_calibration(data, self.needs_left, self.needs_right)
                        .map_err(|_| SwitchSetupError::InvalidCalibration)?;
                let missing_required = (self.needs_left && calibration.left.is_none())
                    || (self.needs_right && calibration.right.is_none());
                if missing_required {
                    self.calibration = Some(calibration);
                    self.queue_step(SwitchSetupStep::FactoryCalibration)
                        .map(SwitchSetupProgress::Send)
                } else {
                    self.calibration = Some(calibration);
                    self.finish_ready()
                }
            }
            SwitchSetupStep::BondHost | SwitchSetupStep::BondKey | SwitchSetupStep::BondCommit => {
                unreachable!()
            }
            #[cfg(feature = "joycon-record-readback-probe")]
            SwitchSetupStep::PairingRecordHeader(_) | SwitchSetupStep::PairingRecordKey(_) => {
                unreachable!("handled by the diagnostic readback path")
            }
            SwitchSetupStep::FactoryCalibration => {
                let mut calibration = self
                    .calibration
                    .ok_or(SwitchSetupError::InvalidCalibration)?;
                let needs_left = self.needs_left && calibration.left.is_none();
                let needs_right = self.needs_right && calibration.right.is_none();
                let factory = parse_factory_switch_calibration(data, needs_left, needs_right)
                    .map_err(|_| SwitchSetupError::InvalidCalibration)?;
                if needs_left {
                    calibration.left = factory.left;
                }
                if needs_right {
                    calibration.right = factory.right;
                }
                self.calibration = Some(calibration);
                self.finish_ready()
            }
        }
    }

    pub fn reports_colors(&self) -> Option<bool> {
        self.reports_colors
    }

    pub fn appearance_request(&mut self, read_colors: bool) -> Option<SwitchOutputPacket> {
        self.calibration()?;
        let packet = if read_colors {
            build_switch_spi_read_packet(
                self.packet_counter,
                SWITCH_COLOR_ADDRESS,
                SWITCH_COLOR_LENGTH,
            )
        } else {
            build_switch_setup_packet(SwitchSetupStep::DeviceInfo, self.packet_counter)
        }?;
        self.packet_counter = self.packet_counter.wrapping_add(1) & 0x0f;
        Some(packet)
    }

    pub fn player_lights(&mut self, mask: u8) -> Option<SwitchOutputPacket> {
        self.calibration()?;
        let packet = build_switch_player_led_packet(self.packet_counter, mask);
        self.packet_counter = self.packet_counter.wrapping_add(1) & 0x0f;
        Some(packet)
    }

    pub fn locator_packet(&mut self, mask: u8, active: bool) -> Option<SwitchOutputPacket> {
        self.calibration()?;
        // The Joy-Con has no speaker. Mix a 640 Hz component for an audible
        // buzz and a 160 Hz component for tactile feedback (moderate amplitude).
        // Linux hid-nintendo's Nintendo rumble encoding: 0x0180 / 0x40,
        // amplitudes 0x64 / 0x0059, identical in each motor field.
        let rumble = if active {
            [0x80, 0x65, 0x40, 0x59, 0x80, 0x65, 0x40, 0x59]
        } else {
            SWITCH_NEUTRAL_RUMBLE
        };
        let packet = build_switch_subcommand_packet(
            self.packet_counter,
            rumble,
            SWITCH_SUBCMD_SET_PLAYER_LIGHTS,
            &[mask],
        )
        .expect("one-byte Switch player light payload");
        self.packet_counter = self.packet_counter.wrapping_add(1) & 0x0f;
        Some(packet)
    }

    pub fn enable_vibration(&mut self) -> Option<SwitchOutputPacket> {
        self.calibration()?;
        let packet = build_switch_subcommand_packet(
            self.packet_counter,
            SWITCH_NEUTRAL_RUMBLE,
            SWITCH_SUBCMD_ENABLE_RUMBLE,
            &[1],
        )
        .expect("one-byte Switch vibration payload");
        self.packet_counter = self.packet_counter.wrapping_add(1) & 0x0f;
        Some(packet)
    }

    fn queue_step(
        &mut self,
        step: SwitchSetupStep,
    ) -> Result<SwitchOutputPacket, SwitchSetupError> {
        let packet = match step {
            SwitchSetupStep::BondHost | SwitchSetupStep::BondKey | SwitchSetupStep::BondCommit => {
                let action = step.bond_action().ok_or(SwitchSetupError::NotStarted)?;
                let (host, _) = self.legacy_joycon.ok_or(SwitchSetupError::NotStarted)?;
                let mut payload = [0; 7];
                payload[0] = action;
                payload[1..].copy_from_slice(&host);
                let len = if action == 1 { 7 } else { 1 };
                build_switch_subcommand_packet(
                    self.packet_counter,
                    SWITCH_NEUTRAL_RUMBLE,
                    SWITCH_SUBCMD_MANUAL_BT_PAIRING,
                    &payload[..len],
                )
            }
            SwitchSetupStep::ManualPair => {
                // Nintendo's manual Bluetooth pairing command as exercised
                // by EGC's original Wii driver. No bond key is extracted.
                let mut payload = [0; 32];
                payload[0] = 0x04;
                let (host, _) = self.legacy_joycon.ok_or(SwitchSetupError::NotStarted)?;
                payload[1..7].copy_from_slice(&host);
                payload[8] = 0x04;
                let host_name = b"<Nintendo Switch";
                payload[9..9 + host_name.len()].copy_from_slice(host_name);
                build_switch_subcommand_packet(
                    self.packet_counter,
                    SWITCH_NEUTRAL_RUMBLE,
                    step.subcommand(),
                    &payload,
                )
            }
            #[cfg(feature = "joycon-record-readback-probe")]
            SwitchSetupStep::PairingRecordHeader(_) | SwitchSetupStep::PairingRecordKey(_) => {
                let (address, length) = step
                    .pairing_record_request()
                    .ok_or(SwitchSetupError::NotStarted)?;
                build_switch_spi_read_packet(self.packet_counter, address, length)
            }
            _ => build_switch_setup_packet(step, self.packet_counter),
        }
        .ok_or(SwitchSetupError::InvalidCalibration)?;
        self.packet_counter = self.packet_counter.wrapping_add(1) & 0x0f;
        self.step = Some(step);
        Ok(packet)
    }

    fn finish_ready(&mut self) -> Result<SwitchSetupProgress, SwitchSetupError> {
        let calibration = self
            .calibration
            .ok_or(SwitchSetupError::InvalidCalibration)?;
        if (self.needs_left && calibration.left.is_none())
            || (self.needs_right && calibration.right.is_none())
        {
            return Err(SwitchSetupError::InvalidCalibration);
        }
        self.step = None;
        Ok(SwitchSetupProgress::Ready(calibration))
    }
}

/// Parsed Switch subcommand ACK report.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SwitchSubcommandAck<'a> {
    pub ack: bool,
    pub ack_type: u8,
    pub subcommand: u8,
    pub data: &'a [u8],
}

/// Bounded Switch HID output packet.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SwitchOutputPacket {
    bytes: [u8; SWITCH_SUBCOMMAND_OUTPUT_BYTES],
    len: usize,
}

impl SwitchOutputPacket {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// Builds a report `0x01` rumble plus subcommand packet.
pub fn build_switch_subcommand_packet(
    packet_counter: u8,
    rumble: [u8; 8],
    subcommand: u8,
    data: &[u8],
) -> Option<SwitchOutputPacket> {
    let len = 11usize.checked_add(data.len())?;
    if len > SWITCH_SUBCOMMAND_OUTPUT_BYTES {
        return None;
    }

    let mut bytes = [0u8; SWITCH_SUBCOMMAND_OUTPUT_BYTES];
    bytes[0] = SWITCH_HID_OUTPUT_SUBCOMMAND;
    bytes[1] = packet_counter & 0x0f;
    bytes[2..10].copy_from_slice(&rumble);
    bytes[10] = subcommand;
    bytes[11..len].copy_from_slice(data);
    Some(SwitchOutputPacket { bytes, len })
}

/// Builds a report `0x10` rumble-only keepalive packet.
pub fn build_switch_rumble_packet(packet_counter: u8, rumble: [u8; 8]) -> SwitchOutputPacket {
    let mut bytes = [0u8; SWITCH_SUBCOMMAND_OUTPUT_BYTES];
    bytes[0] = SWITCH_HID_OUTPUT_RUMBLE_ONLY;
    bytes[1] = packet_counter & 0x0f;
    bytes[2..10].copy_from_slice(&rumble);
    SwitchOutputPacket {
        bytes,
        len: SWITCH_RUMBLE_OUTPUT_BYTES,
    }
}

/// Builds the minimal Joy-Con/Pro init sequence packets.
pub fn build_switch_init_packets(packet_counter: u8) -> [SwitchOutputPacket; 2] {
    [
        build_switch_setup_packet(SwitchSetupStep::LowPower, packet_counter)
            .expect("fixed low-power packet fits"),
        build_switch_setup_packet(SwitchSetupStep::ReportMode, packet_counter.wrapping_add(1))
            .expect("fixed report-mode packet fits"),
    ]
}

/// Build one setup packet. The host and packet fixtures share this path.
pub(crate) fn build_switch_setup_packet(
    step: SwitchSetupStep,
    packet_counter: u8,
) -> Option<SwitchOutputPacket> {
    match step {
        SwitchSetupStep::DeviceInfo => build_switch_subcommand_packet(
            packet_counter,
            SWITCH_NEUTRAL_RUMBLE,
            SWITCH_SUBCMD_DEVICE_INFO,
            &[],
        ),
        SwitchSetupStep::ManualPair
        | SwitchSetupStep::BondHost
        | SwitchSetupStep::BondKey
        | SwitchSetupStep::BondCommit => None,
        #[cfg(feature = "joycon-record-readback-probe")]
        SwitchSetupStep::PairingRecordHeader(_) | SwitchSetupStep::PairingRecordKey(_) => None,
        SwitchSetupStep::LowPower => build_switch_subcommand_packet(
            packet_counter,
            SWITCH_NEUTRAL_RUMBLE,
            SWITCH_SUBCMD_LOW_POWER_MODE,
            &[0],
        ),
        SwitchSetupStep::ReportMode => build_switch_subcommand_packet(
            packet_counter,
            SWITCH_NEUTRAL_RUMBLE,
            SWITCH_SUBCMD_SET_REPORT_MODE,
            &[SWITCH_REPORT_MODE_STANDARD_FULL],
        ),
        SwitchSetupStep::UserCalibration => build_switch_spi_read_packet(
            packet_counter,
            SWITCH_USER_CALIBRATION_ADDRESS,
            SWITCH_USER_CALIBRATION_LENGTH,
        ),
        SwitchSetupStep::FactoryCalibration => build_switch_spi_read_packet(
            packet_counter,
            SWITCH_FACTORY_CALIBRATION_ADDRESS,
            SWITCH_FACTORY_CALIBRATION_LENGTH,
        ),
    }
}

/// Build a read-only SPI request with the Switch little-endian address format.
pub fn build_switch_spi_read_packet(
    packet_counter: u8,
    address: u32,
    length: u8,
) -> Option<SwitchOutputPacket> {
    if length == 0 {
        return None;
    }
    let mut data = [0u8; 5];
    data[..4].copy_from_slice(&address.to_le_bytes());
    data[4] = length;
    build_switch_subcommand_packet(
        packet_counter,
        SWITCH_NEUTRAL_RUMBLE,
        SWITCH_SUBCMD_SPI_FLASH_READ,
        &data,
    )
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum CalibrationParseError {
    Length,
    InvalidRange,
}

/// Parse the user block. A missing magic means that stick needs factory data.
pub(crate) fn parse_user_switch_calibration(
    data: &[u8],
    needs_left: bool,
    needs_right: bool,
) -> Result<SwitchCalibration, CalibrationParseError> {
    if data.len() != usize::from(SWITCH_USER_CALIBRATION_LENGTH) {
        return Err(CalibrationParseError::Length);
    }
    let left = if needs_left && data[0..2] == SWITCH_USER_CALIBRATION_MAGIC {
        Some(parse_stick_calibration(
            &data[2..11],
            true,
            SwitchCalibrationSource::User,
        )?)
    } else {
        None
    };
    let right = if needs_right && data[11..13] == SWITCH_USER_CALIBRATION_MAGIC {
        Some(parse_stick_calibration(
            &data[13..22],
            false,
            SwitchCalibrationSource::User,
        )?)
    } else {
        None
    };
    Ok(SwitchCalibration { left, right })
}

pub(crate) fn parse_factory_switch_calibration(
    data: &[u8],
    needs_left: bool,
    needs_right: bool,
) -> Result<SwitchCalibration, CalibrationParseError> {
    if data.len() != usize::from(SWITCH_FACTORY_CALIBRATION_LENGTH) {
        return Err(CalibrationParseError::Length);
    }
    Ok(SwitchCalibration {
        left: needs_left
            .then(|| parse_stick_calibration(&data[..9], true, SwitchCalibrationSource::Factory))
            .transpose()?,
        right: needs_right
            .then(|| parse_stick_calibration(&data[9..], false, SwitchCalibrationSource::Factory))
            .transpose()?,
    })
}

fn parse_stick_calibration(
    data: &[u8],
    left: bool,
    source: SwitchCalibrationSource,
) -> Result<SwitchStickCalibration, CalibrationParseError> {
    if data.len() != 9 {
        return Err(CalibrationParseError::Length);
    }
    let first = read_stick12_pair(&data[0..3]);
    let second = read_stick12_pair(&data[3..6]);
    let third = read_stick12_pair(&data[6..9]);
    let (center, below, above) = if left {
        (second, third, first)
    } else {
        (first, second, third)
    };
    let x = SwitchAxisCalibration::new(center.0, below.0, above.0)
        .ok_or(CalibrationParseError::InvalidRange)?;
    let y = SwitchAxisCalibration::new(center.1, below.1, above.1)
        .ok_or(CalibrationParseError::InvalidRange)?;
    Ok(SwitchStickCalibration { x, y, source })
}

fn read_stick12_pair(bytes: &[u8]) -> (u16, u16) {
    (read_stick12_x(bytes), read_stick12_y(bytes))
}

/// Builds a player LED subcommand packet.
pub fn build_switch_player_led_packet(packet_counter: u8, led_mask: u8) -> SwitchOutputPacket {
    build_switch_subcommand_packet(
        packet_counter,
        SWITCH_NEUTRAL_RUMBLE,
        SWITCH_SUBCMD_SET_PLAYER_LIGHTS,
        &[led_mask],
    )
    .expect("fixed LED packet fits")
}

/// Writes a Bluetooth HIDP output payload for an L2CAP HID channel.
pub fn write_switch_hidp_output_payload(
    packet: &SwitchOutputPacket,
    out: &mut [u8],
) -> Option<usize> {
    let bytes = packet.bytes();
    let len = 1usize.checked_add(bytes.len())?;
    if out.len() < len {
        return None;
    }
    out[0] = SWITCH_HIDP_OUTPUT_HEADER;
    out[1..len].copy_from_slice(bytes);
    Some(len)
}

/// Returns the HID report bytes from a Bluetooth HIDP input payload.
pub fn switch_report_from_hidp_input(payload: &[u8]) -> Option<&[u8]> {
    let (transaction, parameter, report) = hidp::split_packet(payload)?;
    (transaction == hidp::HIDP_TRANS_DATA && parameter == hidp::HIDP_DATA_RTYPE_INPUT)
        .then_some(report)
}

/// Parses a Switch standard input report. Accepts the first 12 bytes needed for buttons/sticks.
pub fn parse_switch_standard_report(report: &[u8]) -> Option<SwitchStandardReport> {
    let report_id = report.first().copied()?;
    if !matches!(report_id, 0x30..=0x33) || report.len() < 12 {
        return None;
    }

    Some(SwitchStandardReport {
        report_id,
        timer: report[1],
        battery_connection: report[2],
        right_buttons: report[3],
        shared_buttons: report[4],
        left_buttons: report[5],
        left_stick_x: read_stick12_x(&report[6..9]),
        left_stick_y: read_stick12_y(&report[6..9]),
        right_stick_x: read_stick12_x(&report[9..12]),
        right_stick_y: read_stick12_y(&report[9..12]),
    })
}

/// Parses a Switch report `0x21` subcommand ACK.
pub fn parse_switch_subcommand_ack(report: &[u8]) -> Option<SwitchSubcommandAck<'_>> {
    if report.first().copied()? != SWITCH_HID_INPUT_SUBCOMMAND_ACK || report.len() < 15 {
        return None;
    }
    let ack = report[13];
    Some(SwitchSubcommandAck {
        ack: ack & 0x80 != 0,
        ack_type: ack & 0x7f,
        subcommand: report[14],
        data: &report[15..],
    })
}

fn read_stick12_x(bytes: &[u8]) -> u16 {
    bytes[0] as u16 | (((bytes[1] as u16) & 0x0f) << 8)
}

fn read_stick12_y(bytes: &[u8]) -> u16 {
    ((bytes[1] as u16) >> 4) | ((bytes[2] as u16) << 4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{vec, vec::Vec};

    fn ack_report(subcommand: u8, data: &[u8], ack: bool) -> Vec<u8> {
        let mut report = vec![0u8; 15 + data.len()];
        report[0] = SWITCH_HID_INPUT_SUBCOMMAND_ACK;
        report[13] = if ack { 0x80 } else { 0 };
        report[14] = subcommand;
        report[15..].copy_from_slice(data);
        report
    }

    fn spi_ack(subcommand: u8, address: u32, data: &[u8]) -> Vec<u8> {
        spi_ack_padded(subcommand, address, data, 15 + 5 + data.len())
    }

    fn spi_ack_padded(subcommand: u8, address: u32, data: &[u8], report_len: usize) -> Vec<u8> {
        let mut echo = address.to_le_bytes().to_vec();
        echo.push(data.len() as u8);
        echo.extend_from_slice(data);
        let mut report = ack_report(subcommand, &echo, true);
        report.resize(report_len, 0);
        report
    }

    #[cfg(feature = "joycon-record-readback-probe")]
    #[test]
    fn joycon_record_readback_skips_foreign_keys_and_detects_reversed_candidate() {
        let mut setup = SwitchSetupEngine::new_legacy_joycon(true, [1, 2, 3, 4, 5, 6], [7; 6]);
        setup.enable_pairing_record_readback();
        setup.queue_step(SwitchSetupStep::BondKey).unwrap();
        let reply = [
            2, 0xaa, 0xbb, 0x88, 0x99, 0xee, 0xff, 0xcc, 0xdd, 0x22, 0x33, 0x00, 0x11, 0x66, 0x77,
            0x44, 0x55,
        ];
        let expected_key = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let SwitchSetupProgress::Send(commit) =
            setup.receive(&ack_report(1, &reply, true)).unwrap()
        else {
            panic!("key response must request commit");
        };
        assert_eq!(&commit.bytes()[10..], &[1, 3]);
        let SwitchSetupProgress::Send(header) = setup.receive(&ack_report(1, &[3], true)).unwrap()
        else {
            panic!("commit must request a record header");
        };
        assert_eq!(&header.bytes()[10..], &[0x10, 0, 0x20, 0, 0, 10]);
        let other = [0x95, 0x22, 0, 0, 8, 8, 8, 8, 8, 8];
        let SwitchSetupProgress::Send(header) =
            setup.receive(&spi_ack(0x10, 0x2000, &other)).unwrap()
        else {
            panic!("foreign record must not expose its key");
        };
        assert_eq!(&header.bytes()[10..], &[0x10, 0x26, 0x20, 0, 0, 10]);
        let ours = [0x95, 0x22, 0, 0, 6, 5, 4, 3, 2, 1];
        let SwitchSetupProgress::Send(key) = setup.receive(&spi_ack(0x10, 0x2026, &ours)).unwrap()
        else {
            panic!("matched Wii header must request exactly its key");
        };
        assert_eq!(&key.bytes()[10..], &[0x10, 0x30, 0x20, 0, 0, 16]);
        let mut reversed = expected_key;
        reversed.reverse();
        let mut direct = setup;
        direct
            .receive(&spi_ack(0x10, 0x2030, &expected_key))
            .unwrap();
        assert_eq!(
            direct.pairing_record_readback(),
            Some(PairingRecordReadback::Match)
        );
        setup.receive(&spi_ack(0x10, 0x2030, &reversed)).unwrap();
        assert_eq!(
            setup.pairing_record_readback(),
            Some(PairingRecordReadback::Reversed)
        );
        assert_eq!(
            setup.pending_subcommand(),
            Some(SWITCH_SUBCMD_SET_REPORT_MODE)
        );
        assert!(!alloc::format!("{setup:?}").contains("204, 221, 238, 255"));
    }

    #[cfg(feature = "joycon-record-readback-probe")]
    #[test]
    fn joycon_record_readback_distinguishes_erased_bad_layout_limit_and_timeout() {
        use PairingRecordReadback as R;
        let mut setup = SwitchSetupEngine::new_legacy_joycon(true, [1, 2, 3, 4, 5, 6], [7; 6]);
        setup.enable_pairing_record_readback();
        setup
            .queue_step(SwitchSetupStep::PairingRecordHeader(0))
            .unwrap();
        for (frame, expected) in [
            (spi_ack(0x10, 0x2000, &[0xff; 10]), R::NotFoundBeforeErased),
            (spi_ack(0x10, 0x2000, &[0x07; 10]), R::InvalidLayout),
            (ack_report(0x10, &[], false), R::Unavailable),
        ] {
            let mut run = setup;
            run.receive(&frame).unwrap();
            assert_eq!(run.pairing_record_readback(), Some(expected));
            assert_eq!(
                run.pending_subcommand(),
                Some(SWITCH_SUBCMD_SET_REPORT_MODE)
            );
        }
        let stale = spi_ack(0x10, 0x8010, &[0; 10]);
        assert_eq!(setup.receive(&stale).unwrap(), SwitchSetupProgress::Ignored);
        let mut bounded = setup;
        let last = 0x2000 + (16 - 1) * 0x26;
        bounded
            .queue_step(SwitchSetupStep::PairingRecordHeader(15))
            .unwrap();
        let other = [0x95, 0x22, 0, 0, 7, 7, 7, 7, 7, 7];
        bounded.receive(&spi_ack(0x10, last, &other)).unwrap();
        assert_eq!(bounded.pairing_record_readback(), Some(R::InspectionLimit));
        let retry = setup.retry().unwrap();
        assert_eq!(&retry.bytes()[10..], &[0x10, 0, 0x20, 0, 0, 10]);
        setup.retry().unwrap();
        assert_eq!(setup.pairing_record_readback(), Some(R::Unavailable));
    }

    fn start_pairing(bond: bool) -> SwitchSetupEngine {
        let mut setup = SwitchSetupEngine::new_legacy_joycon(true, [7; 6], [6; 6]);
        if bond {
            setup.try_session_bond();
        }
        setup.start().unwrap();
        setup
            .receive(&ack_report(2, &[3, 1, 1, 0, 6, 6, 6, 6, 6, 6, 0, 0], true))
            .unwrap();
        setup.receive(&ack_report(8, &[], true)).unwrap();
        setup
    }

    #[test]
    fn pairing_ack_ordinary_legacy_payload_is_opaque() {
        let setup = start_pairing(false);
        assert_eq!(setup.step, Some(SwitchSetupStep::ManualPair));
        for byte in 0..=u8::MAX {
            let mut legacy = setup;
            legacy.receive(&ack_report(1, &[byte], true)).unwrap();
            assert_eq!(legacy.step, Some(SwitchSetupStep::ReportMode));
            assert!(legacy.session_key.is_none());
        }
    }

    fn pending_bond_commit() -> SwitchSetupEngine {
        let mut setup = start_pairing(true);
        let mut key_reply = [0x42; 17];
        key_reply[0] = 2;
        for report in [
            ack_report(1, &[1, 6, 6, 6, 6, 6, 6], true),
            ack_report(1, &key_reply, true),
        ] {
            assert!(matches!(
                setup.receive(&report),
                Ok(SwitchSetupProgress::Send(_))
            ));
        }
        assert_eq!(setup.step, Some(SwitchSetupStep::BondCommit));
        setup
    }

    #[test]
    fn pairing_ack_late_commit_cannot_complete_manual_fallback() {
        let mut setup = pending_bond_commit();
        setup.retry().unwrap();
        setup.retry().unwrap();
        assert_eq!(setup.step, Some(SwitchSetupStep::ManualPair));
        assert!(setup.session_key.is_none());
        for success in [true, false] {
            let before = setup;
            assert_eq!(
                setup.receive(&ack_report(1, &[3], success)),
                Ok(SwitchSetupProgress::Ignored)
            );
            assert_eq!(setup, before);
        }
    }

    #[test]
    fn pairing_ack_other_action_nack_does_not_cancel_commit() {
        let mut setup = pending_bond_commit();
        setup.retry().unwrap();
        let before = setup;
        assert_eq!(
            setup.receive(&ack_report(1, &[2], false)),
            Ok(SwitchSetupProgress::Ignored)
        );
        assert_eq!(setup, before);
        setup.receive(&ack_report(1, &[3], true)).unwrap();
        assert_eq!(setup.step, Some(SwitchSetupStep::ReportMode));
        assert!(setup.session_key.is_some());
    }

    #[test]
    fn pairing_ack_current_or_untagged_nack_falls_back_and_accepts_legacy_reply() {
        for nack in [&[3][..], &[], &[0]] {
            let mut setup = pending_bond_commit();
            setup.receive(&ack_report(1, nack, false)).unwrap();
            assert_eq!(setup.step, Some(SwitchSetupStep::ManualPair));
            assert!(setup.session_key.is_none());
            for data in [&[][..], &[0; 20], &[4]] {
                let mut legacy = setup;
                legacy.receive(&ack_report(1, data, true)).unwrap();
                assert_eq!(legacy.step, Some(SwitchSetupStep::ReportMode));
                assert!(legacy.session_key.is_none());
            }
        }
    }

    fn empty_user_calibration() -> [u8; 22] {
        [0; 22]
    }

    fn factory_calibration_fixture() -> [u8; 18] {
        [
            0xe8, 0xc3, 0x44, 0xd0, 0x47, 0x83, 0x84, 0x03, 0x32, 0xd0, 0x47, 0x83, 0x84, 0x03,
            0x32, 0xe8, 0xc3, 0x44,
        ]
    }

    #[test]
    fn hidp_output_writes_fixed_packet_and_preserves_short_buffer() {
        let packet = build_switch_player_led_packet(16, 5);
        let mut output = [0xa5; 13];
        assert_eq!(
            write_switch_hidp_output_payload(&packet, &mut output[..12]),
            None
        );
        assert_eq!(output, [0xa5; 13]);
        assert_eq!(
            write_switch_hidp_output_payload(&packet, &mut output),
            Some(13)
        );
        assert_eq!(output, [0xa2, 1, 0, 0, 1, 64, 64, 0, 1, 64, 64, 48, 5]);
    }

    #[test]
    fn hidp_input_and_standard_report_check_headers_lengths_and_values() {
        let payload = [
            0xa1, 0x30, 7, 0x91, 0x12, 0x34, 0x56, 0x23, 0x61, 0x45, 0x89, 0xc7, 0xab,
        ];
        let report = switch_report_from_hidp_input(&payload).unwrap();
        let parsed = parse_switch_standard_report(report).unwrap();
        assert_eq!(
            (parsed.report_id, parsed.timer, parsed.battery_connection),
            (0x30, 7, 0x91)
        );
        assert_eq!(
            (
                parsed.right_buttons,
                parsed.shared_buttons,
                parsed.left_buttons
            ),
            (0x12, 0x34, 0x56)
        );
        assert_eq!((parsed.left_stick_x, parsed.left_stick_y), (0x123, 0x456));
        assert_eq!((parsed.right_stick_x, parsed.right_stick_y), (0x789, 0xabc));
        assert!(switch_report_from_hidp_input(&[]).is_none());
        assert!(switch_report_from_hidp_input(&[0xa2, 0x30]).is_none());
        assert!(parse_switch_standard_report(&report[..11]).is_none());
        let mut wrong_id = [0u8; 12];
        wrong_id[0] = 0x34;
        assert!(parse_switch_standard_report(&wrong_id).is_none());
    }

    #[test]
    fn initialization_and_rumble_have_independent_expected_bytes() {
        let init = build_switch_init_packets(14);
        assert_eq!(init[0].bytes(), &[1, 14, 0, 1, 64, 64, 0, 1, 64, 64, 8, 0]);
        assert_eq!(init[1].bytes(), &[1, 15, 0, 1, 64, 64, 0, 1, 64, 64, 3, 48]);
        assert_eq!(
            build_switch_player_led_packet(16, 5).bytes(),
            &[1, 0, 0, 1, 64, 64, 0, 1, 64, 64, 48, 5]
        );
        assert_eq!(
            build_switch_rumble_packet(17, SWITCH_NEUTRAL_RUMBLE).bytes(),
            &[16, 1, 0, 1, 64, 64, 0, 1, 64, 64]
        );
        assert!(build_switch_subcommand_packet(0, SWITCH_NEUTRAL_RUMBLE, 3, &[0; 54]).is_none());
    }
    #[test]
    fn ack_and_nack_are_distinct_and_short_replies_are_rejected() {
        let mut packet = [0u8; 15];
        packet[0] = 33;
        packet[13] = 128;
        packet[14] = 3;
        let ack = parse_switch_subcommand_ack(&packet).unwrap();
        assert!(ack.ack);
        assert_eq!(ack.subcommand, 3);
        packet[13] = 0;
        assert!(!parse_switch_subcommand_ack(&packet).unwrap().ack);
        assert!(parse_switch_subcommand_ack(&packet[..14]).is_none());
    }

    #[test]
    fn spi_calibration_read_packet_has_fixed_little_endian_fixture() {
        assert_eq!(
            build_switch_spi_read_packet(15, 0x8010, 22)
                .unwrap()
                .bytes(),
            &[1, 15, 0, 1, 64, 64, 0, 1, 64, 64, 16, 16, 128, 0, 0, 22]
        );
        assert!(build_switch_spi_read_packet(0, 0x8010, 0).is_none());
    }

    #[test]
    fn user_and_factory_calibration_fixtures_decode_without_defaults() {
        let user = [
            0xb2, 0xa1, // left user calibration marker
            0xe8, 0xc3, 0x44, // left x/y max above center
            0xd0, 0x47, 0x83, // left x/y center
            0x84, 0x03, 0x32, // left x/y min below center
            0xb2, 0xa1, // right user calibration marker
            0xd0, 0x47, 0x83, // right x/y center
            0x84, 0x03, 0x32, // right x/y min below center
            0xe8, 0xc3, 0x44, // right x/y max above center
        ];
        let calibration = parse_user_switch_calibration(&user, true, true).unwrap();
        let left = calibration.left.unwrap();
        assert_eq!((left.x.min, left.x.center, left.x.max), (1100, 2000, 3000));
        assert_eq!((left.y.min, left.y.center, left.y.max), (1300, 2100, 3200));
        assert_eq!(left.source, SwitchCalibrationSource::User);
        assert_eq!(left.x.normalize(1100), Some(-32767));
        assert_eq!(left.x.normalize(2000), Some(0));
        assert_eq!(left.x.normalize(3000), Some(32767));
        assert_eq!(left.x.normalize(4096), None);

        let factory = [
            0xe8, 0xc3, 0x44, 0xd0, 0x47, 0x83, 0x84, 0x03, 0x32, 0xd0, 0x47, 0x83, 0x84, 0x03,
            0x32, 0xe8, 0xc3, 0x44,
        ];
        let fallback = parse_factory_switch_calibration(&factory, true, true).unwrap();
        assert_eq!(
            fallback.left.unwrap().source,
            SwitchCalibrationSource::Factory
        );
        assert_eq!(
            fallback.right.unwrap().source,
            SwitchCalibrationSource::Factory
        );
    }

    #[test]
    fn absent_user_magic_is_distinct_from_malformed_calibration() {
        let mut absent = [0u8; 22];
        absent[2..11].copy_from_slice(&[0xe8, 0xc3, 0x44, 0xd0, 0x47, 0x83, 0x84, 0x03, 0x32]);
        let user = parse_user_switch_calibration(&absent, true, true).unwrap();
        assert!(user.left.is_none());
        assert!(user.right.is_none());

        let mut malformed = absent;
        malformed[..2].copy_from_slice(&SWITCH_USER_CALIBRATION_MAGIC);
        malformed[2..11].fill(0);
        assert_eq!(
            parse_user_switch_calibration(&malformed, true, true),
            Err(CalibrationParseError::InvalidRange)
        );
        assert_eq!(
            parse_factory_switch_calibration(&[0; 18], true, true),
            Err(CalibrationParseError::InvalidRange)
        );
        assert_eq!(
            parse_factory_switch_calibration(&[0; 17], true, true),
            Err(CalibrationParseError::Length)
        );
    }

    #[test]
    fn shared_setup_waits_for_ack_and_valid_factory_calibration() {
        let mut setup = SwitchSetupEngine::new(true, true);
        assert_eq!(setup.pending_subcommand(), None);
        assert_eq!(setup.calibration(), None);
        assert_eq!(
            setup.start().unwrap().bytes(),
            &[1, 0, 0, 1, 64, 64, 0, 1, 64, 64, 8, 0]
        );
        assert_eq!(
            setup.pending_subcommand(),
            Some(SWITCH_SUBCMD_LOW_POWER_MODE)
        );
        let report_mode = setup
            .receive(&ack_report(SWITCH_SUBCMD_LOW_POWER_MODE, &[], true))
            .unwrap();
        let SwitchSetupProgress::Send(report_mode) = report_mode else {
            panic!("low-power ACK must request report mode");
        };
        assert_eq!(
            setup.pending_subcommand(),
            Some(SWITCH_SUBCMD_SET_REPORT_MODE)
        );
        assert_eq!(
            report_mode.bytes(),
            &[1, 1, 0, 1, 64, 64, 0, 1, 64, 64, 3, 48]
        );
        let user_read = setup
            .receive(&ack_report(SWITCH_SUBCMD_SET_REPORT_MODE, &[], true))
            .unwrap();
        let SwitchSetupProgress::Send(user_read) = user_read else {
            panic!("report-mode ACK must request user calibration");
        };
        assert_eq!(
            user_read.bytes(),
            &[1, 2, 0, 1, 64, 64, 0, 1, 64, 64, 16, 16, 128, 0, 0, 22]
        );
        let factory_read = setup
            .receive(&spi_ack_padded(
                SWITCH_SUBCMD_SPI_FLASH_READ,
                SWITCH_USER_CALIBRATION_ADDRESS,
                &empty_user_calibration(),
                49,
            ))
            .unwrap();
        let SwitchSetupProgress::Send(factory_read) = factory_read else {
            panic!("missing user magic must request factory calibration");
        };
        assert_eq!(setup.calibration(), None);
        assert_eq!(
            factory_read.bytes(),
            &[1, 3, 0, 1, 64, 64, 0, 1, 64, 64, 16, 61, 96, 0, 0, 18]
        );
        let ready = setup
            .receive(&spi_ack_padded(
                SWITCH_SUBCMD_SPI_FLASH_READ,
                SWITCH_FACTORY_CALIBRATION_ADDRESS,
                &factory_calibration_fixture(),
                64,
            ))
            .unwrap();
        let SwitchSetupProgress::Ready(calibration) = ready else {
            panic!("valid factory calibration must finish setup");
        };
        assert_eq!(
            calibration.left.unwrap().source,
            SwitchCalibrationSource::Factory
        );
        assert_eq!(
            calibration.right.unwrap().source,
            SwitchCalibrationSource::Factory
        );
        assert!(!setup.is_pending());
        assert_eq!(setup.pending_subcommand(), None);
        assert_eq!(setup.calibration(), Some(calibration));
    }

    #[test]
    fn shared_setup_ignores_wrong_ack_and_rejects_nack_or_bad_spi_echo() {
        let mut setup = SwitchSetupEngine::new(true, true);
        setup.start().unwrap();
        assert_eq!(
            setup
                .receive(&ack_report(SWITCH_SUBCMD_SET_REPORT_MODE, &[], true))
                .unwrap(),
            SwitchSetupProgress::Ignored
        );
        assert!(setup.is_pending());
        assert_eq!(
            setup.receive(&ack_report(SWITCH_SUBCMD_LOW_POWER_MODE, &[], false)),
            Err(SwitchSetupError::NegativeAck)
        );

        let mut setup = SwitchSetupEngine::new(true, true);
        setup.start().unwrap();
        setup
            .receive(&ack_report(SWITCH_SUBCMD_LOW_POWER_MODE, &[], true))
            .unwrap();
        setup
            .receive(&ack_report(SWITCH_SUBCMD_SET_REPORT_MODE, &[], true))
            .unwrap();
        let malformed = spi_ack(
            SWITCH_SUBCMD_SPI_FLASH_READ,
            SWITCH_USER_CALIBRATION_ADDRESS + 1,
            &empty_user_calibration(),
        );
        assert_eq!(
            setup.receive(&malformed),
            Err(SwitchSetupError::MalformedAck)
        );
        assert!(setup.is_pending());

        let short = spi_ack_padded(
            SWITCH_SUBCMD_SPI_FLASH_READ,
            SWITCH_USER_CALIBRATION_ADDRESS,
            &empty_user_calibration()[..21],
            41,
        );
        assert_eq!(setup.receive(&short), Err(SwitchSetupError::MalformedAck));
    }

    #[test]
    fn shared_setup_retry_is_bounded_and_keeps_the_pending_step() {
        let mut setup = SwitchSetupEngine::new(true, true);
        let first = setup.start().unwrap();
        let retry = setup.retry().unwrap();
        assert_eq!(first.bytes()[10], SWITCH_SUBCMD_LOW_POWER_MODE);
        assert_eq!(retry.bytes()[10], SWITCH_SUBCMD_LOW_POWER_MODE);
        assert_eq!(retry.bytes()[1], 1);
        assert_eq!(setup.retry(), Err(SwitchSetupError::RetryLimit));
        assert!(setup.is_pending());
    }
}
