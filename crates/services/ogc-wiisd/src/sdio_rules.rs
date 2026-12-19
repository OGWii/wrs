//! Bounds and command type values for the Wii SDIO host controller.

const SDIO_PAGE_BYTES: usize = 4096;
pub(crate) const SDIOCMD_TYPE_NODATA: u32 = 0;
pub(super) const SDIOCMD_TYPE_READ: u32 = 1;
pub(super) const SDIOCMD_TYPE_TRANSFER: u32 = 3;
pub(super) const SDIO_CMD_READMULTIBLOCK: u32 = 0x12;
pub(crate) const SDIO_READ_BUFFER_ALIGNMENT: usize = 64;

pub(super) const SDIO_STATUS_CARD_INSERTED: i32 = 0x1;

pub(super) fn inserted_status(status: i32) -> Result<bool, i32> {
    if status < 0 {
        Err(status)
    } else {
        Ok(status & SDIO_STATUS_CARD_INSERTED != 0)
    }
}

// The Wii IOS /dev/sdio/slot0 GETSTATUS flag for the reader's lock sensor.
const SDIO_STATUS_CARD_LOCKED: i32 = 0x4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WritePermissionError {
    Status(i32),
    NotPresent,
    Locked,
}

pub(super) fn write_permission(status: i32) -> Result<(), WritePermissionError> {
    if !inserted_status(status).map_err(WritePermissionError::Status)? {
        return Err(WritePermissionError::NotPresent);
    }
    if status & SDIO_STATUS_CARD_LOCKED != 0 {
        return Err(WritePermissionError::Locked);
    }
    Ok(())
}

/// Failure to acquire a usable SD card.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartupError {
    Unavailable,
    CardStatus(i32),
    Shutdown,
}

// True means this call acquired the transport, not that media is present.
pub(super) fn start_transport(
    initialized: bool,
    initialize: impl FnOnce() -> bool,
) -> Result<bool, StartupError> {
    if initialized {
        Ok(false)
    } else if initialize() {
        Ok(true)
    } else {
        Err(StartupError::Unavailable)
    }
}

pub(super) fn require_card(
    started: bool,
    presence: Result<bool, i32>,
    shutdown: impl FnOnce() -> bool,
) -> Result<bool, StartupError> {
    let error = match presence {
        Ok(true) => return Ok(started),
        Ok(false) => StartupError::Unavailable,
        Err(status) => StartupError::CardStatus(status),
    };
    if started && !shutdown() {
        return Err(StartupError::Shutdown);
    }
    Err(error)
}

/// IOS's transfer command type is shared by read and write commands.
pub(crate) fn dma_writes_buffer(command: u32, command_type: u32) -> bool {
    command_type == SDIOCMD_TYPE_READ
        || (command_type == SDIOCMD_TYPE_TRANSFER && command == SDIO_CMD_READMULTIBLOCK)
}

pub(crate) fn transfer_length(block_count: u32, block_size: u32) -> Option<usize> {
    block_count
        .checked_mul(block_size)
        .map(|length| length as usize)
}

pub(crate) fn block_range(lba: u64, length: usize, capacity: u64) -> Option<(u32, u32)> {
    if length == 0 || !length.is_multiple_of(512) {
        return None;
    }
    let count = u32::try_from(length / 512).ok()?;
    let start = u32::try_from(lba).ok()?;
    let end = lba.checked_add(u64::from(count))?;
    (end <= capacity && end <= u64::from(u32::MAX) + 1).then_some((start, count))
}

// CSD bytes are big-endian: register bit 127 is bit 7 of byte 0.
fn csd_bits(csd: &[u8; 16], msb: u32, lsb: u32) -> Option<u32> {
    if msb >= 128 || lsb > msb || msb - lsb >= 32 {
        return None;
    }
    let mut value = 0;
    for bit in (lsb..=msb).rev() {
        let byte = csd[((127 - bit) / 8) as usize];
        value = (value << 1) | u32::from((byte >> (bit % 8)) & 1);
    }
    Some(value)
}

pub(super) fn decode_sector_count(csd: &[u8; 16]) -> Option<u64> {
    match csd_bits(csd, 127, 126)? {
        0 => {
            let c_size = u64::from(csd_bits(csd, 73, 62)?);
            let c_size_mult = csd_bits(csd, 49, 47)?;
            let read_bl_len = csd_bits(csd, 83, 80)?;
            // Convert the CSD capacity in bytes to 512-byte sectors.
            let shift = c_size_mult.checked_add(read_bl_len)?.checked_sub(7)?;
            (c_size + 1).checked_shl(shift)
        }
        1 => {
            let c_size = u64::from(csd_bits(csd, 69, 48)?);
            (c_size + 1).checked_mul(1024)
        }
        _ => None,
    }
}

/// IOS CMD9 returns four SDHCI response words, low register first.
/// The controller strips the low eight wire bits from the response.
pub(super) fn decode_ios_sector_count(response: &[u8; 16], sdhc: bool) -> Option<u64> {
    let mut ordered = [0; 16];
    for (out, word) in ordered
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(response.as_chunks::<4>().0.iter().rev())
    {
        *out = *word;
    }
    // The upper byte of the packed register is reserved. Restore the
    // canonical bit positions, leaving the unused CRC and end bit zero.
    ordered.copy_within(1.., 0);
    ordered[15] = 0;
    if csd_bits(&ordered, 127, 126)? != u32::from(sdhc) {
        return None;
    }
    decode_sector_count(&ordered)
}

/// Return whether one read transfer stays within a single 4 KiB page.
///
/// Empty transfers have no DMA range. Other commands do not use this
/// IOS path restriction. A non-empty read transfer needs a non-null Wii
/// address, a representable end address, and a length no larger than one page.
pub(crate) fn read_range_valid(cmd_type: u32, address: usize, length: usize) -> bool {
    if cmd_type != SDIOCMD_TYPE_READ || length == 0 {
        return true;
    }
    if address == 0
        || u32::try_from(address).is_err()
        || length > SDIO_READ_BUFFER_ALIGNMENT
        || !address.is_multiple_of(SDIO_READ_BUFFER_ALIGNMENT)
        || length > SDIO_PAGE_BYTES
    {
        return false;
    }

    let Some(last_address) = address.checked_add(length - 1) else {
        return false;
    };
    u32::try_from(last_address).is_ok()
        && address / SDIO_PAGE_BYTES == last_address / SDIO_PAGE_BYTES
}

#[cfg(test)]
mod tests {
    use super::{SDIO_READ_BUFFER_ALIGNMENT, read_range_valid, transfer_length};

    const READ: u32 = super::SDIOCMD_TYPE_READ;
    const WRITE: u32 = 2;
    const TRANSFER: u32 = super::SDIOCMD_TYPE_TRANSFER;

    #[test]
    fn borrowed_transport_survives_absence_and_status_errors() {
        let started = super::start_transport(true, || panic!("restarted")).unwrap();
        assert!(!started);
        for (status, expected) in [
            (1, Ok(false)),
            (0, Err(super::StartupError::Unavailable)),
            (-37, Err(super::StartupError::CardStatus(-37))),
        ] {
            assert_eq!(
                super::require_card(started, super::inserted_status(status), || panic!("closed")),
                expected
            );
        }
    }

    #[test]
    fn new_transport_is_released_only_on_failed_presence() {
        let started = super::start_transport(false, || true).unwrap();
        assert!(started);
        for (status, expected) in [
            (1, Ok(true)),
            (0, Err(super::StartupError::Unavailable)),
            (-37, Err(super::StartupError::CardStatus(-37))),
        ] {
            let mut closed = false;
            let result = super::require_card(started, super::inserted_status(status), || {
                closed = true;
                true
            });
            assert_eq!(closed, expected.is_err());
            assert_eq!(result, expected);
        }
        assert_eq!(
            super::require_card(started, Ok(false), || false),
            Err(super::StartupError::Shutdown)
        );
        assert_eq!(
            super::start_transport(false, || false),
            Err(super::StartupError::Unavailable)
        );
    }

    #[test]
    fn status_error_is_not_card_removal() {
        assert_eq!(super::inserted_status(-3), Err(-3));
        assert_eq!(super::inserted_status(0), Ok(false));
        assert_eq!(super::inserted_status(0x10001), Ok(true));
    }

    #[test]
    fn decodes_csd_v1_capacity_from_cross_byte_fields() {
        // READ_BL_LEN=9, C_SIZE=1023, C_SIZE_MULT=0: 2 MiB.
        let csd = [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0x00, 0xff, 0xc0, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ];
        assert_eq!(super::csd_bits(&csd, 83, 80), Some(9));
        assert_eq!(super::csd_bits(&csd, 73, 62), Some(1023));
        assert_eq!(super::decode_sector_count(&csd), Some(4096));
    }

    #[test]
    fn decodes_csd_v2_capacity_up_to_the_last_addressable_sector() {
        // CSD_STRUCTURE=1, C_SIZE=7: 4 MiB.
        let mut csd = [
            0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ];
        assert_eq!(super::decode_sector_count(&csd), Some(8192));
        // Maximum 22-bit C_SIZE: exactly 2^32 sectors, not zero.
        csd[7..10].copy_from_slice(&[0x3f, 0xff, 0xff]);
        assert_eq!(super::decode_sector_count(&csd), Some(1_u64 << 32));
    }

    #[test]
    fn decodes_wii_cmd9_capture_as_sd_hc() {
        let response = [
            0x80, 0x0a, 0x40, 0x00, 0x00, 0x1d, 0xdd, 0x7f, 0x32, 0x5b, 0x59, 0x00, 0x00, 0x40,
            0x0e, 0x00,
        ];
        assert_eq!(
            super::decode_ios_sector_count(&response, true),
            Some(7_829_504)
        );
        assert_eq!(super::decode_ios_sector_count(&response, false), None);
    }

    #[test]
    fn decodes_dolphin_32_mib_cmd9_capture_as_sd_sc() {
        let response = [
            0x80, 0x24, 0x00, 0x40, 0xff, 0xff, 0xfd, 0x7f, 0x03, 0x5b, 0x59, 0x83, 0x00, 0x00,
            0x07, 0xf0,
        ];
        assert_eq!(
            super::decode_ios_sector_count(&response, false),
            Some(65_536)
        );
        assert_eq!(super::decode_ios_sector_count(&response, true), None);
        assert_eq!(super::decode_ios_sector_count(&[0; 16], false), None);
    }

    #[test]
    fn rejects_absent_and_unsupported_csd_without_panicking() {
        assert_eq!(super::decode_sector_count(&[0; 16]), None);
        let mut csd = [0; 16];
        csd[0] = 0x80; // CSD_STRUCTURE=2 is not supported by this driver.
        assert_eq!(super::decode_sector_count(&csd), None);
        assert_eq!(super::csd_bits(&csd, 128, 127), None);
        assert_eq!(super::csd_bits(&csd, 0, 1), None);
        assert_eq!(super::csd_bits(&csd, 127, 95), None);
    }

    #[test]
    fn command_types_match_the_libogc_sdio_contract() {
        assert_eq!(super::SDIOCMD_TYPE_NODATA, 0);
        assert_eq!(READ, 1);
        assert_eq!(WRITE, 2);
        assert_eq!(TRANSFER, 3);
    }

    #[test]
    fn distinguishes_dma_reads_from_writes_despite_the_shared_transfer_type() {
        assert!(super::dma_writes_buffer(0x12, TRANSFER));
        assert!(super::dma_writes_buffer(0x06, READ));
        assert!(!super::dma_writes_buffer(0x19, TRANSFER));
        assert!(!super::dma_writes_buffer(0x07, TRANSFER));
    }

    #[test]
    fn accepts_aligned_read_ranges_at_page_edges() {
        assert!(read_range_valid(READ, 0x8000_0000, 64));
        assert!(read_range_valid(READ, 0x8000_0fc0, 64));
        assert!(read_range_valid(
            READ,
            0x8000_0000,
            SDIO_READ_BUFFER_ALIGNMENT
        ));
    }

    #[test]
    fn rejects_a_read_transfer_that_crosses_a_page() {
        assert!(!read_range_valid(READ, 0x8000_0fe0, 64));
        assert!(!read_range_valid(READ, 0x8000_0fff, 2));
        assert!(!read_range_valid(READ, 0x8000_0001, 64));
        assert!(!read_range_valid(READ, 0x8000_0000, 65));
    }

    #[test]
    fn rejects_null_oversized_and_wrapping_read_ranges() {
        assert!(!read_range_valid(READ, 0, 64));
        assert!(!read_range_valid(READ, 0x8000_0000, 4097));
        assert!(!read_range_valid(READ, u32::MAX as usize, 2));
        assert!(!read_range_valid(READ, u32::MAX as usize - 15, 32));
    }

    #[test]
    fn rejects_transfer_length_overflow_before_pointer_access() {
        assert_eq!(transfer_length(1, 64), Some(64));
        assert_eq!(transfer_length(u32::MAX, 1), Some(u32::MAX as usize));
        assert_eq!(transfer_length(u32::MAX, 2), None);
    }

    #[test]
    fn block_device_ranges_match_geometry_and_sector_size() {
        assert_eq!(super::block_range(0, 512, 2048), Some((0, 1)));
        assert_eq!(super::block_range(2046, 1024, 2048), Some((2046, 2)));
        assert_eq!(super::block_range(2048, 512, 2048), None);
        assert_eq!(super::block_range(2047, 1024, 2048), None);
        assert_eq!(super::block_range(0, 513, 2048), None);
        assert_eq!(super::block_range(0, 0, 2048), None);
        assert_eq!(super::block_range(u64::MAX, 512, 2048), None);
        let maximum = u64::from(u32::MAX) + 1;
        assert_eq!(
            super::block_range(u64::from(u32::MAX), 512, maximum),
            Some((u32::MAX, 1))
        );
        assert_eq!(super::block_range(maximum, 512, maximum + 1), None);
        assert_eq!(
            super::block_range(u64::from(u32::MAX), 1024, maximum + 1),
            None
        );
    }

    #[test]
    fn empty_and_other_commands_keep_their_existing_range_rules() {
        assert!(read_range_valid(READ, 0, 0));
        for cmd_type in [super::SDIOCMD_TYPE_NODATA, WRITE, TRANSFER] {
            assert!(read_range_valid(cmd_type, 0, 8192));
            assert!(read_range_valid(cmd_type, 0x8000_0fe0, 64));
        }
    }
}

#[cfg(test)]
mod write_protect_tests {
    use super::*;

    #[test]
    fn write_requires_a_present_unlocked_card() {
        assert_eq!(write_permission(0x110001), Ok(()));
        assert_eq!(
            write_permission(0x110005),
            Err(WritePermissionError::Locked)
        );
        assert_eq!(
            write_permission(0x110000),
            Err(WritePermissionError::NotPresent)
        );
        assert_eq!(write_permission(0x4), Err(WritePermissionError::NotPresent));
        assert_eq!(
            write_permission(-39),
            Err(WritePermissionError::Status(-39))
        );
        assert_eq!(
            inserted_status(0x110005),
            Ok(true),
            "locked cards remain readable"
        );
    }
}
