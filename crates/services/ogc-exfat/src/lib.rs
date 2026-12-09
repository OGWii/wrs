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
    /// The block device could not read a sector.
    Io,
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
