//! Error codes matching HBC Reborn's `sdk/mii/mii.h` (`MII_OK`, `MII_E_*`).

use core::fmt;

/// Result type returned by `ogc-mii` operations.
pub type MiiResult<T> = Result<T, MiiError>;

/// Errors returned by Mii data, database, Wii Remote, resource, body, FX, and
/// drawing operations. Negative codes match `MII_E_*` in `sdk/mii/mii.h`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum MiiError {
    /// `MII_E_IO` (-1): a NAND or Wii Remote transfer failed part way.
    Io = -1,
    /// `MII_E_FORMAT` (-2): the data, archive, or database is not in a valid Wii format.
    Format = -2,
    /// `MII_E_FULL` (-3): no free slot.
    Full = -3,
    /// `MII_E_MEM` (-4): out of memory.
    Mem = -4,
    /// `MII_E_ARG` (-5): invalid argument (slot out of range, bad size, invalid handle).
    Arg = -5,
    /// `MII_E_INVALID` (-6): Mii failed Wii validation (`mii_check`).
    Invalid = -6,
    /// `MII_E_EXISTS` (-7): a Mii with that creation ID is already in another slot.
    Exists = -7,
    /// `MII_E_EMPTY` (-8): no Mii in that slot.
    Empty = -8,
    /// `MII_E_CRC` (-9): a 76-byte Mii whose CRC-16/XMODEM does not match.
    Crc = -9,
    /// `MII_E_NO_REMOTE` (-10): no Wii Remote connected on that channel.
    NoRemote = -10,
    /// `MII_E_TIMEOUT` (-11): the Wii Remote did not answer.
    Timeout = -11,
    /// `MII_E_VERIFY` (-12): what was read back differs from what was written.
    Verify = -12,
    /// `MII_E_CHANGED` (-13): `RFL_DB.dat` changed since it was loaded.
    Changed = -13,
    /// `MII_E_DENIED` (-14): IOS refused the file.
    Denied = -14,
    /// `MII_E_NO_FILE` (-15): missing `RFL_DB.dat`, `RFL_Res.dat`, body, or effect file.
    NoFile = -15,
    /// `MII_E_UNSUPPORTED` (-16): Wii Remote EEPROM access is unsupported on this backend.
    Unsupported = -16,
}

impl MiiError {
    /// Returns the signed C `MII_E_*` integer code.
    pub const fn code(self) -> i32 {
        self as i32
    }

    /// Maps a C `MII_E_*` negative code back to `MiiError`, if known.
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            -1 => Some(Self::Io),
            -2 => Some(Self::Format),
            -3 => Some(Self::Full),
            -4 => Some(Self::Mem),
            -5 => Some(Self::Arg),
            -6 => Some(Self::Invalid),
            -7 => Some(Self::Exists),
            -8 => Some(Self::Empty),
            -9 => Some(Self::Crc),
            -10 => Some(Self::NoRemote),
            -11 => Some(Self::Timeout),
            -12 => Some(Self::Verify),
            -13 => Some(Self::Changed),
            -14 => Some(Self::Denied),
            -15 => Some(Self::NoFile),
            -16 => Some(Self::Unsupported),
            _ => None,
        }
    }

    /// Human-readable description matching `mii_strerror()` in `sdk/mii/mii.c`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Io => "a NAND or Wii Remote transfer failed",
            Self::Format => "the data is not as the Wii makes it; nothing was written",
            Self::Full => "no free slot",
            Self::Mem => "out of memory",
            Self::Arg => "bad argument",
            Self::Invalid => "the Wii would not accept this Mii",
            Self::Exists => "that Mii is already in another slot",
            Self::Empty => "no Mii there",
            Self::Crc => "the Mii's CRC does not match",
            Self::NoRemote => "no Wii Remote connected there",
            Self::Timeout => "the Wii Remote did not answer",
            Self::Verify => "what was read back differs from what was written",
            Self::Changed => "the Mii database changed since it was loaded",
            Self::Denied => "IOS refused the file",
            Self::NoFile => "no Mii database: the Mii Channel has never been opened",
            Self::Unsupported => "this libogc's Wii Remote table was not found",
        }
    }
}

impl fmt::Display for MiiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Returns the C `mii_strerror()` string for an integer status code (`>= 0` => `"done"`).
pub const fn mii_strerror(result: i32) -> &'static str {
    if result >= 0 {
        return "done";
    }
    match MiiError::from_code(result) {
        Some(err) => err.as_str(),
        None => "unknown error",
    }
}
