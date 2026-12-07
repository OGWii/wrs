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
        Ok(-6) => Ok(-11),   // IOS EAGAIN -> newlib EAGAIN
        Ok(-76) => Ok(-110), // IOS ETIMEDOUT -> newlib ETIMEDOUT
        other => other,
    }
}

fn checked_host_id(value: i32) -> Result<i32, i32> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_only_retryable_socket_replies_not_transport_errors_or_addresses() {
        assert_eq!(startup_socket_result(Ok(-6)), Ok(-11));
        assert_eq!(startup_socket_result(Ok(-76)), Ok(-110));
        assert_eq!(startup_socket_result(Err(-6)), Err(-6));
        assert_eq!(startup_socket_result(Ok(-12)), Ok(-12));
        let address = 0xc0a8_0203u32 as i32;
        assert_eq!(startup_socket_result(Ok(address)), Ok(address));
    }

    #[test]
    fn startup_checks_signed_unicast_addresses_after_startup() {
        for address in [
            0x0a00_00f2u32,
            0x8000_0001,
            0xac10_0002,
            0xc0a8_0203,
            0xdfff_fffe,
        ] {
            let mut calls = 0;
            assert_eq!(
                startup_network_ip(
                    -110,
                    || {
                        calls += 1;
                        Ok(0)
                    },
                    || Ok(address as i32),
                    || {}
                ),
                Ok(address as i32)
            );
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn dhcp_can_assign_192_168_after_zero_host_ids() {
        let mut queries = 0;
        let mut startups = 0;
        let mut waits = 0;
        let address = 0xc0a8_0203u32 as i32;
        assert_eq!(
            startup_network_ip(
                -110,
                || {
                    startups += 1;
                    Ok(0)
                },
                || {
                    queries += 1;
                    Ok(if queries < 3 { 0 } else { address })
                },
                || waits += 1,
            ),
            Ok(address)
        );
        assert_eq!((queries, startups, waits), (3, 1, 2));
    }

    #[test]
    fn cancellation_while_waiting_for_dhcp_does_not_restart_sockets() {
        use core::cell::Cell;

        let cancelled = Cell::new(false);
        let mut startups = 0;
        let mut queries = 0;
        let result = startup_network_ip(
            -110,
            || {
                startups += 1;
                Ok(0)
            },
            || {
                queries += 1;
                if cancelled.get() { Err(-100) } else { Ok(0) }
            },
            || cancelled.set(true),
        );
        assert_eq!(result, Err(-100));
        assert_eq!((startups, queries), (1, 2));
    }

    #[test]
    fn negative_startup_and_query_errors_remain_failures() {
        for error in [-1, -4, -6, -110, -10000] {
            assert_eq!(
                startup_network_ip(-110, || Ok(error), || panic!("query after error"), || {}),
                Err(error)
            );
            assert_eq!(retry_network_ip(-110, || Err(error), || {}), Err(error));
        }
    }

    #[test]
    fn zero_address_still_times_out_with_the_existing_retry_bound() {
        let mut queries = 0;
        let mut waits = 0;
        assert_eq!(
            retry_network_ip(
                -110,
                || {
                    queries += 1;
                    Ok(0)
                },
                || waits += 1
            ),
            Err(-110)
        );
        assert_eq!(queries, 101);
        assert_eq!(waits, 100);
    }
}
