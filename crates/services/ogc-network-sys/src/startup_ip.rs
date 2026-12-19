//! Trace the most recent startup host-ID query without retaining assigned IPs.

use super::startup_ip_core::{MAX_NETWORK_IP_RETRIES, checked_host_id, startup_socket_result};

#[cfg(test)]
use super::startup_ip_core::{retry_network_ip, startup_network_ip, startup_timeout_status};

/// The most recent host-ID query state in an SDK initialization attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum HostIpState {
    NotStarted,
    Waiting,
    NoAddress,
    Assigned,
    IpcError,
    IosError,
    Exhausted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostIpTrace {
    pub state: HostIpState,
    pub queries: u32,
    pub zero_replies: u32,
    /// Raw IPC or IOS error. Successful IP addresses are not stored here.
    pub raw_error: i32,
    pub wc24_fallback: bool,
}

impl HostIpTrace {
    pub const EMPTY: Self = Self {
        state: HostIpState::NotStarted,
        queries: 0,
        zero_replies: 0,
        raw_error: 0,
        wc24_fallback: false,
    };

    pub(super) fn query_started(&mut self) {
        self.queries += 1;
        self.state = HostIpState::Waiting;
        self.raw_error = 0;
    }

    pub(super) fn query_finished(&mut self, raw: Result<i32, i32>) {
        match raw {
            Err(error) => {
                self.state = HostIpState::IpcError;
                self.raw_error = error;
            }
            Ok(0) => {
                self.state = HostIpState::NoAddress;
                self.zero_replies += 1;
            }
            Ok(value)
                if checked_host_id(startup_socket_result(Ok(value)).unwrap_or(value)).is_err() =>
            {
                self.state = HostIpState::IosError;
                self.raw_error = value;
            }
            Ok(_) => self.state = HostIpState::Assigned,
        }
    }

    pub(super) fn startup_finished(&mut self, result: Result<i32, i32>, timeout_error: i32) {
        if result == Err(timeout_error)
            && self.state == HostIpState::NoAddress
            && self.zero_replies == MAX_NETWORK_IP_RETRIES as u32 + 1
        {
            self.state = HostIpState::Exhausted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traces_raw_timeout_and_exhaustion_without_confusing_ip_or_ipc() {
        let mut trace = HostIpTrace::EMPTY;
        trace.wc24_fallback = true;
        trace.query_started();
        trace.query_finished(Ok(-76));
        trace.startup_finished(Err(startup_timeout_status()), startup_timeout_status());
        assert_eq!(trace.state, HostIpState::IosError);
        assert_eq!(trace.raw_error, -76);
        trace.query_started();
        trace.query_finished(Err(-6));
        assert_eq!(trace.state, HostIpState::IpcError);
        assert_eq!(trace.raw_error, -6);
        trace.query_started();
        trace.query_finished(Ok(0xc0a8_0203u32 as i32));
        assert_eq!(trace.state, HostIpState::Assigned);
        assert_eq!(trace.raw_error, 0);
        assert!(trace.wc24_fallback);

        let mut trace = HostIpTrace::EMPTY;
        let result = retry_network_ip(
            startup_timeout_status(),
            || {
                trace.query_started();
                trace.query_finished(Ok(0));
                Ok(0)
            },
            || {},
        );
        trace.startup_finished(result, startup_timeout_status());
        assert_eq!(result, Err(-116));
        assert_eq!(trace.queries, 101);
        assert_eq!(trace.zero_replies, 101);
        assert_eq!(trace.state, HostIpState::Exhausted);
    }

    #[test]
    fn normalizes_only_retryable_socket_replies_not_transport_errors_or_addresses() {
        assert_eq!(startup_socket_result(Ok(-6)), Ok(-11));
        assert_eq!(startup_socket_result(Ok(-76)), Ok(-116));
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
                    startup_timeout_status(),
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
                startup_timeout_status(),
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
            startup_timeout_status(),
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
                startup_network_ip(
                    startup_timeout_status(),
                    || Ok(error),
                    || panic!("query after error"),
                    || {},
                ),
                Err(error)
            );
            assert_eq!(
                retry_network_ip(startup_timeout_status(), || Err(error), || {}),
                Err(error)
            );
        }
    }

    #[test]
    fn zero_address_still_times_out_with_the_existing_retry_bound() {
        let mut queries = 0;
        let mut waits = 0;
        assert_eq!(
            retry_network_ip(
                startup_timeout_status(),
                || {
                    queries += 1;
                    Ok(0)
                },
                || waits += 1
            ),
            Err(-116)
        );
        assert_eq!(queries, 101);
        assert_eq!(waits, 100);
    }
}
