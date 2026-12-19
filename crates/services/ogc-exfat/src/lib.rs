#![no_std]

//! exFAT volumes on Wii and GameCube block devices.

extern crate alloc;

#[cfg(test)]
extern crate std;

#[cfg(any(test, target_arch = "powerpc"))]
mod reader;

#[cfg(any(test, target_arch = "powerpc"))]
mod context_read;

#[cfg(any(test, target_arch = "powerpc"))]
mod disc;

#[cfg(any(test, target_arch = "powerpc"))]
mod usb;

#[cfg(target_arch = "powerpc")]
pub use usb::UsbVolume;

#[cfg(any(test, target_arch = "powerpc"))]
pub use disc::{DirectoryHandle, File, FileInfo, ReadHandle, Volume};
/// Result of a filesystem operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// The boot record or partition geometry is invalid.
    InvalidBoot,
    /// The device or filesystem layout is unsupported.
    Unsupported,
    /// The on-disk metadata is inconsistent.
    Corrupt,
    /// The block device could not transfer a sector.
    Io,
    /// The Wii SD path rejected a request or returned an IOS command error.
    /// A missing command identifies a local rejection before submission.
    SdSector {
        sector: u32,
        writing: bool,
        command: Option<u32>,
        status: i32,
    },
    /// No file or directory matches the name.
    NotFound,
    /// A path component or listing target is a file.
    NotDirectory,
    /// The open target is a directory.
    IsDirectory,
    /// A path has an invalid name component.
    InvalidPath,
    /// A file or directory handle belongs to another volume.
    InvalidHandle,
    /// The device or volume does not permit writes.
    ReadOnly,
    /// The volume has no free clusters for the requested operation.
    NoSpace,
    /// The volume was not cleanly closed and needs external recovery.
    Dirty,
    /// A file with this name already exists.
    AlreadyExists,
}

impl Error {
    /// Wii IOS rejects CMD25 with -10 when the slot's write-protect pin
    /// is active. Do not treat an unrelated IOS or local error as a lock.
    pub const fn is_sd_write_protected(self) -> bool {
        matches!(
            self,
            Self::SdSector {
                writing: true,
                command: Some(25),
                status: -10,
                ..
            }
        )
    }
}

#[cfg(test)]
mod sd_write_protection_tests {
    use super::Error;

    #[test]
    fn only_the_ios_write_protection_status_is_classified_as_locked() {
        let sector = |writing, command, status| Error::SdSector {
            sector: 2048,
            writing,
            command,
            status,
        };
        assert!(sector(true, Some(25), -10).is_sd_write_protected());
        assert!(!sector(true, Some(25), -4).is_sd_write_protected());
        assert!(!sector(true, None, -10).is_sd_write_protected());
        assert!(!sector(true, Some(7), -10).is_sd_write_protected());
        assert!(!sector(false, Some(18), -10).is_sd_write_protected());
        assert!(!Error::Io.is_sd_write_protected());
    }
}
