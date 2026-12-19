//! IOS socket error translation. Values are from devkitPPC newlib errno.h.

#[cfg(any(not(gamecube), test))]
use super::socket_errno::IOS_ERRNO;

#[cfg(any(not(gamecube), test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NetError {
    pub domain: u32,
    pub code: i32,
}
#[cfg(any(not(gamecube), test))]
impl NetError {
    pub const fn local(code: i32) -> Self {
        Self { domain: 3, code }
    }
    pub fn reply(result: Result<i32, i32>) -> Result<i32, Self> {
        match result {
            Err(code) => Err(Self { domain: 2, code }),
            Ok(code) if code < 0 => Err(Self { domain: 1, code }),
            Ok(value) => Ok(value),
        }
    }
    pub fn encoded(self) -> i64 {
        (0x8000_0000_0000_0000u64 | ((self.domain as u64) << 32) | (self.code as u32 as u64)) as i64
    }
    pub fn decode(value: i64) -> Self {
        Self {
            domain: ((value as u64 >> 32) & 0x7fff_ffff) as u32,
            code: value as i32,
        }
    }
    pub fn errno(self) -> i32 {
        match self.domain {
            3 => self.code,
            // IPC transport failures are distinct from IOS socket replies.
            // These values are the IPC_* constants in ogc-ipc, not indices
            // into the socket service's IOS_ERRNO table.
            2 => match self.code {
                -4 => 22,
                -5 | -22 => 12,
                -6 => 2,
                -8 => 11,
                _ => 5,
            },
            1 => self
                .code
                .checked_neg()
                .and_then(|code| IOS_ERRNO.get(code as usize).copied())
                .unwrap_or(5),
            _ => 5,
        }
    }
    pub fn retryable(self) -> bool {
        self.domain == 1 && matches!(self.code, -6 | -27)
    }
}
