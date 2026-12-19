//! SO_GETHOSTID returns IPv4 bits through a signed IOS result register.
//!
//! Unicast addresses from 128.0.0.0 through 223.255.255.255 have the sign bit
//! set. Do not interpret those addresses as errors. Negative error codes and
//! reserved multicast/class-E values remain errors; zero means DHCP is pending.

/// Translate only the two socket-service statuses that callers retry.
/// Transport submission errors stay in their own domain; for example IPC
/// -6 is ENOENT, not the socket service's EAGAIN. Do not transform IP bits.
pub(super) fn startup_socket_result(reply: Result<i32, i32>) -> Result<i32, i32> {
    match reply {
        Ok(-6) => Ok(-11), // IOS EAGAIN -> newlib EAGAIN
        Ok(-76) => Ok(startup_timeout_status()),
        other => other,
    }
}

pub(super) fn checked_host_id(value: i32) -> Result<i32, i32> {
    if value < 0 && (value as u32 >> 24) >= 224 {
        Err(value)
    } else {
        Ok(value)
    }
}

pub(super) const MAX_NETWORK_IP_RETRIES: usize = 100;

pub(super) fn retry_network_ip(
    timeout_error: i32,
    mut query: impl FnMut() -> Result<i32, i32>,
    mut wait: impl FnMut(),
) -> Result<i32, i32> {
    for attempt in 0..=MAX_NETWORK_IP_RETRIES {
        let host_id = checked_host_id(query()?)?;
        if host_id != 0 {
            return Ok(host_id);
        }
        if attempt < MAX_NETWORK_IP_RETRIES {
            wait();
        }
    }
    Err(timeout_error)
}

pub(super) fn startup_network_ip(
    timeout_error: i32,
    startup: impl FnOnce() -> Result<i32, i32>,
    query: impl FnMut() -> Result<i32, i32>,
    wait: impl FnMut(),
) -> Result<i32, i32> {
    let result = startup()?;
    if result < 0 {
        return Err(result);
    }
    retry_network_ip(timeout_error, query, wait)
}

/// Return the signed target ABI status used for local and IOS timeouts.
pub(super) fn startup_timeout_status() -> i32 {
    super::socket_errno::convert_ios_error(-76)
}
