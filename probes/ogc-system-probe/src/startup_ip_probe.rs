//! Probe-local synthetic checks, with no device or logger dependency.
#[allow(dead_code)]
#[path = "../../../crates/services/ogc-network-sys/src/socket_error.rs"]
mod socket_error;
#[allow(dead_code)]
#[path = "../../../crates/services/ogc-network-sys/src/startup_ip.rs"]
mod startup_ip;

pub(super) fn dhcp_retry() -> (Result<i32, i32>, u32, u32, u32) {
    let mut starts = 0;
    let mut queries = 0;
    let mut waits = 0;
    let address = 0xc0a8_0203u32 as i32;
    let result = startup_ip::startup_network_ip(
        -110,
        || {
            starts += 1;
            Ok(0)
        },
        || {
            queries += 1;
            Ok(if queries < 3 { 0 } else { address })
        },
        || waits += 1,
    );
    (result, starts, queries, waits)
}

// The standalone probe exercises the same sibling binding on timeout cases.
#[allow(dead_code)]
pub(super) fn timeout_observation(raw: i32) -> [u32; 6] {
    let timeout = startup_ip::startup_timeout_status();
    let ios = startup_ip::startup_socket_result(Ok(raw));
    let transport = startup_ip::startup_socket_result(Err(raw));
    let mut queries = 0;
    let mut waits = 0;
    let exhausted = startup_ip::retry_network_ip(
        timeout,
        || {
            queries += 1;
            Ok(0)
        },
        || waits += 1,
    );
    let Ok(ios) = ios else { return [0; 6] };
    let Err(transport) = transport else {
        return [0; 6];
    };
    let Err(exhausted) = exhausted else {
        return [0; 6];
    };
    [
        timeout as u32,
        ios as u32,
        transport as u32,
        exhausted as u32,
        queries,
        waits,
    ]
}
