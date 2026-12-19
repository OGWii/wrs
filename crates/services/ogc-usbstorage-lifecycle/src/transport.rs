//! USB transport state changes shared by the driver and host failure tests.

pub const CLOSED_USB_HANDLE: i32 = -1;

/// A successful USB open returns an opaque token, not a signed status.
/// USB v5 vendor tokens have the high bit set.
pub const fn usb_handle_is_open(handle: i32) -> bool {
    handle != CLOSED_USB_HANDLE
}

/// Close a drained storage transport without closing the shared IOS host.
pub fn close_storage_transport(
    handle: &mut i32,
    release_vendor: impl FnOnce(i32) -> i32,
    close_legacy: impl FnOnce(&mut i32) -> i32,
) -> i32 {
    if *handle < CLOSED_USB_HANDLE {
        let result = release_vendor(*handle);
        if result >= 0 {
            *handle = CLOSED_USB_HANDLE;
        }
        result
    } else {
        close_legacy(handle)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BotResetStep {
    ClassReset,
    DelayMs(u64),
    ClearInHalt,
    ClearOutHalt,
}

/// Complete reset recovery and return the first failed operation.
pub fn reset(run: impl FnMut(BotResetStep) -> i32) -> i32 {
    reset_inner(run, None)
}

fn reset_inner(mut run: impl FnMut(BotResetStep) -> i32, timeout: Option<i32>) -> i32 {
    let mut result = run(BotResetStep::ClassReset);
    if Some(result) == timeout {
        return result;
    }
    for step in [
        BotResetStep::DelayMs(60),
        BotResetStep::ClearInHalt,
        BotResetStep::DelayMs(10),
        BotResetStep::ClearOutHalt,
        BotResetStep::DelayMs(10),
    ] {
        let next_result = run(step);
        if Some(next_result) == timeout {
            return next_result;
        }
        if result >= 0 && next_result < 0 {
            result = next_result;
        }
    }
    result
}

/// Run recovery only for an ordinary transport error.
pub fn recover_without_timeout<T>(
    result: i32,
    timeout: i32,
    recover: impl FnOnce() -> T,
) -> Option<T> {
    (result < 0 && result != timeout).then(recover)
}

/// Convert a device report into the count of supported BOT logical units.
pub const fn reported_lun_count(maximum: u8) -> u8 {
    if maximum <= 15 { maximum + 1 } else { 1 }
}

/// Abort recovery if a USB request times out. Its completion may still be pending.
pub fn reset_until_timeout(timeout: i32, run: impl FnMut(BotResetStep) -> i32) -> i32 {
    reset_inner(run, Some(timeout))
}

/// Perform the normal SCSI INQUIRY probe with at most one retry.
pub fn inquiry_device_type(timeout: i32, mut attempt: impl FnMut(&mut [u8; 36]) -> i32) -> i32 {
    let mut response = [0u8; 36];
    let first = attempt(&mut response);
    if first == timeout {
        return first;
    }
    if first >= 0 {
        return i32::from(response[0] & 0x1f);
    }
    response.fill(0);
    let second = attempt(&mut response);
    if second >= 0 {
        i32::from(response[0] & 0x1f)
    } else {
        second
    }
}

/// Prepare a logical unit before Read Capacity.
pub fn prepare_lun(
    timeout: i32,
    mut clear: impl FnMut() -> i32,
    mut reset: impl FnMut() -> i32,
    mut inquiry: impl FnMut() -> i32,
) -> Result<(), i32> {
    let clear_result = clear();
    if clear_result == timeout {
        return Err(timeout);
    }
    // For ordinary errors, keep the C preparation order and let Read Capacity
    // provide the final result. A timeout can still own the transport.
    if clear_result < 0 && (reset() == timeout || clear() == timeout) {
        return Err(timeout);
    }
    if inquiry() == timeout {
        return Err(timeout);
    }
    Ok(())
}

/// Commit the suspended state only after the USB request succeeds.
pub fn suspend(suspended: &mut u8, fd: i32, suspend_device: impl FnOnce(i32) -> i32) -> i32 {
    if *suspended == 1 {
        return 0;
    }
    let result = suspend_device(fd);
    if result < 0 {
        return result;
    }
    *suspended = 1;
    0
}

/// Store the command and its length in a zeroed Bulk-Only command wrapper.
pub fn encode_command(wrapper: &mut [u8; 31], command: &[u8]) -> bool {
    if command.is_empty() || command.len() > 16 {
        return false;
    }
    wrapper[14] = command.len().max(6) as u8;
    wrapper[15..].fill(0);
    wrapper[15..15 + command.len()].copy_from_slice(command);
    true
}

pub fn command_write_result(received: i32, short_write: i32) -> i32 {
    if received == 31 {
        0
    } else if received >= 0 {
        short_write
    } else {
        received
    }
}

/// Resume a suspended device before issuing a command.
pub fn resume(suspended: &mut u8, request: impl FnOnce() -> i32) -> i32 {
    if *suspended != 1 {
        return 0;
    }
    let result = request();
    if result >= 0 {
        *suspended = 0;
    }
    result
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DataError {
    Transport(i32),
    ScsiStatus,
    Residue,
}

/// Check the terminal result of a complete block read or write.
pub fn data_result(result: i32, status: u8, residue: u32) -> Result<i32, DataError> {
    if result < 0 {
        Err(DataError::Transport(result))
    } else if status != 0 {
        Err(DataError::ScsiStatus)
    } else if residue != 0 {
        Err(DataError::Residue)
    } else {
        Ok(result)
    }
}

/// A malformed Bulk-Only Transport command status wrapper.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CswError {
    Signature,
    Tag,
}

/// Decode the 13-byte little-endian command status wrapper.
pub fn decode_csw(
    csw: &[u8; 13],
    expected_tag: u32,
    status: &mut u8,
    residue: &mut u32,
) -> Result<(), CswError> {
    let signature = u32::from_le_bytes(csw[0..4].try_into().unwrap());
    let tag = u32::from_le_bytes(csw[4..8].try_into().unwrap());
    // C publishes the response only after validating the signature, but
    // before validating the tag. Keep the previous outputs on bad signature.
    if signature != 0x5342_5355 {
        return Err(CswError::Signature);
    }
    *residue = u32::from_le_bytes(csw[8..12].try_into().unwrap());
    *status = csw[12];
    if tag != expected_tag {
        return Err(CswError::Tag);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    const STEPS: [BotResetStep; 6] = [
        BotResetStep::ClassReset,
        BotResetStep::DelayMs(60),
        BotResetStep::ClearInHalt,
        BotResetStep::DelayMs(10),
        BotResetStep::ClearOutHalt,
        BotResetStep::DelayMs(10),
    ];

    #[test]
    fn csw_validates_signature_before_copying_and_tag_after_copying() {
        let mut csw = [0u8; 13];
        csw[0..4].copy_from_slice(&0x5342_5354u32.to_le_bytes());
        csw[4..8].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        csw[8..12].copy_from_slice(&0x1122_3344u32.to_le_bytes());
        csw[12] = 1;
        let mut status = 0xa5;
        let mut residue = 0xa5a5_a5a5;
        assert_eq!(
            decode_csw(&csw, 0, &mut status, &mut residue),
            Err(CswError::Signature)
        );
        assert_eq!((status, residue), (0xa5, 0xa5a5_a5a5));
        csw[0..4].copy_from_slice(&0x5342_5355u32.to_le_bytes());
        assert_eq!(
            decode_csw(&csw, 0, &mut status, &mut residue),
            Err(CswError::Tag)
        );
        assert_eq!((status, residue), (1, 0x1122_3344));
        assert_eq!(
            decode_csw(&csw, 0x1234_5678, &mut status, &mut residue),
            Ok(())
        );
    }

    #[test]
    fn reset_reports_each_failure_and_completes_recovery_in_order() {
        for failure in 0..STEPS.len() {
            let mut calls = Vec::new();
            let result = reset(|step| {
                calls.push(step);
                if calls.len() - 1 == failure { -55 } else { 0 }
            });
            assert_eq!(result, -55);
            assert_eq!(calls, STEPS);
        }
    }

    #[test]
    fn reset_preserves_the_first_error() {
        let mut calls = 0;
        assert_eq!(
            reset(|_| {
                calls += 1;
                -40 - calls
            }),
            -41
        );
        assert_eq!(calls, 6);
    }

    #[test]
    fn timed_out_request_does_not_submit_recovery() {
        const TIMEOUT: i32 = -10008;
        assert_eq!(
            recover_without_timeout(TIMEOUT, TIMEOUT, || panic!("submitted recovery")),
            None::<()>,
        );
        assert_eq!(
            recover_without_timeout(32, TIMEOUT, || panic!("recovered success")),
            None::<()>,
        );
        assert_eq!(recover_without_timeout(-5, TIMEOUT, || -7), Some(-7));
    }

    #[test]
    fn timed_out_class_reset_does_not_clear_either_endpoint() {
        const TIMEOUT: i32 = -10008;
        let mut calls = Vec::new();
        let result = reset_until_timeout(TIMEOUT, |step| {
            calls.push(step);
            if step == BotResetStep::ClassReset {
                TIMEOUT
            } else {
                0
            }
        });
        assert_eq!(result, TIMEOUT);
        assert_eq!(calls, [BotResetStep::ClassReset]);
    }

    #[test]
    fn disconnected_vendor_storage_releases_its_claim_without_closing_an_ios_fd() {
        let vendor = 0x8001_2233u32 as i32;
        let mut handle = vendor;
        assert_eq!(
            close_storage_transport(
                &mut handle,
                |id| {
                    assert_eq!(id, vendor);
                    -17
                },
                |_| panic!("vendor token is not an IOS FD")
            ),
            -17,
        );
        assert_eq!(handle, vendor);
        assert_eq!(
            close_storage_transport(
                &mut handle,
                |id| {
                    assert_eq!(id, vendor);
                    0
                },
                |_| panic!("vendor token is not an IOS FD")
            ),
            0,
        );
        assert_eq!(handle, CLOSED_USB_HANDLE);
        handle = 8;
        assert_eq!(
            close_storage_transport(
                &mut handle,
                |_| panic!("legacy handle is an IOS FD"),
                |fd| {
                    assert_eq!(*fd, 8);
                    *fd = CLOSED_USB_HANDLE;
                    0
                }
            ),
            0,
        );
        assert_eq!(handle, CLOSED_USB_HANDLE);
    }

    #[test]
    fn command_length_does_not_truncate_twelve_or_sixteen_byte_commands() {
        for (size, declared) in [(1, 6), (6, 6), (10, 10), (12, 12), (16, 16)] {
            let mut wrapper = [0xa5; 31];
            assert!(encode_command(&mut wrapper, &[0x42; 16][..size]));
            assert_eq!(wrapper[14], declared);
            assert_eq!(&wrapper[15..15 + size], &[0x42; 16][..size]);
            assert!(wrapper[15 + size..].iter().all(|byte| *byte == 0));
        }
    }

    #[test]
    fn a_zero_byte_command_write_is_not_success() {
        for (received, expected) in [(31, 0), (30, -50), (0, -50), (-13, -13)] {
            assert_eq!(command_write_result(received, -50), expected);
        }
    }

    #[test]
    fn failed_resume_leaves_the_device_suspended() {
        let mut suspended = 1;
        assert_eq!(resume(&mut suspended, || -17), -17);
        assert_eq!(suspended, 1);
        assert_eq!(resume(&mut suspended, || 0), 0);
        assert_eq!(suspended, 0);
        assert_eq!(resume(&mut suspended, || panic!("unneeded resume")), 0);
    }

    #[test]
    fn block_io_rejects_a_failed_csw_even_when_usb_transferred_every_byte() {
        assert_eq!(data_result(0, 0, 0), Ok(0));
        assert_eq!(data_result(0, 1, 0), Err(DataError::ScsiStatus));
        assert_eq!(data_result(0, 2, 0), Err(DataError::ScsiStatus));
        assert_eq!(data_result(0, 0, 1), Err(DataError::Residue));
        assert_eq!(data_result(-42, 2, 1), Err(DataError::Transport(-42)));
    }

    #[test]
    fn inquiry_stops_on_timeout_but_retries_an_ordinary_error() {
        const TIMEOUT: i32 = -10008;
        let mut calls = 0;
        assert_eq!(
            inquiry_device_type(TIMEOUT, |_| {
                calls += 1;
                TIMEOUT
            }),
            TIMEOUT
        );
        assert_eq!(calls, 1);
        calls = 0;
        assert_eq!(
            inquiry_device_type(TIMEOUT, |response| {
                calls += 1;
                assert_eq!(response[0], 0);
                response[0] = 0xe5;
                if calls == 1 { -5 } else { 0 }
            }),
            5
        );
        assert_eq!(calls, 2);
    }

    #[test]
    fn mount_preparation_stops_at_each_timeout_but_not_ordinary_errors() {
        use core::cell::Cell;

        const TIMEOUT: i32 = -10008;
        for failure in 1..=5 {
            let calls = Cell::new(0);
            let next = || {
                calls.set(calls.get() + 1);
                if calls.get() == failure { TIMEOUT } else { -55 }
            };
            let result = prepare_lun(TIMEOUT, next, next, next);
            assert_eq!(result, if failure <= 4 { Err(TIMEOUT) } else { Ok(()) });
            assert_eq!(calls.get(), failure.min(4));
        }
    }

    #[test]
    fn invalid_bot_lun_reports_fall_back_to_lun_zero() {
        for (report, count) in [(0, 1), (8, 9), (15, 16), (16, 1), (254, 1), (255, 1)] {
            assert_eq!(reported_lun_count(report), count, "GET_MAX_LUN={report}");
        }
    }

    #[test]
    fn reset_success_requires_all_recovery_steps() {
        let mut calls = Vec::new();
        assert_eq!(
            reset(|step| {
                calls.push(step);
                0
            }),
            0
        );
        assert_eq!(calls, STEPS);
    }

    #[test]
    fn suspend_failure_preserves_state_and_allows_retry() {
        let mut suspended = 0;
        assert_eq!(
            suspend(&mut suspended, 23, |fd| {
                assert_eq!(fd, 23);
                -55
            }),
            -55
        );
        assert_eq!(suspended, 0);
        assert_eq!(
            suspend(&mut suspended, 23, |fd| {
                assert_eq!(fd, 23);
                0
            }),
            0
        );
        assert_eq!(suspended, 1);
        assert_eq!(
            suspend(&mut suspended, 23, |_| panic!("already suspended")),
            0
        );
    }
}

#[cfg(test)]
mod usb_handle_tests {
    use super::*;

    #[test]
    fn vendor_handles_are_open_even_with_the_sign_bit_set() {
        assert!(usb_handle_is_open(0x8001_0101_u32 as i32));
        assert!(usb_handle_is_open(17));
        assert!(!usb_handle_is_open(CLOSED_USB_HANDLE));
    }
}
