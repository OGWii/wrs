use super::{ReadAt, ReadError, read_session};
use core::ops::DerefMut;
use ogc_exfat::{Error, ReadHandle, UsbVolume};

/// Read-only file on an existing USB exFAT session. Pass a mutable
/// volume borrow or a scoped mutable guard. Dropping the image releases
/// the borrow, not the USB slot. The mount owner still checks cleanup.
pub struct UsbExfatImage<V> {
    volume: V,
    handle: ReadHandle,
    len: u64,
}

impl<V: DerefMut<Target = UsbVolume>> UsbExfatImage<V> {
    /// Open one file using the session's volume-relative path.
    pub fn open(mut volume: V, path: &str) -> Result<Self, Error> {
        let mut handle = volume.open(path)?;
        let len = volume.handle_len(&mut handle)?;
        Ok(Self {
            volume,
            handle,
            len,
        })
    }
}

impl<V: DerefMut<Target = UsbVolume>> ReadAt for UsbExfatImage<V> {
    type Error = Error;

    /// The length at open, not a check that the USB device is still present.
    fn len(&self) -> u64 {
        self.len
    }

    /// Check the bound session on every request. Never use output after
    /// an error, including removal during a transfer.
    fn read_at(&mut self, offset: u64, output: &mut [u8]) -> Result<usize, ReadError<Error>> {
        read_session(self.len, offset, output, |pos, part| {
            self.volume.seek_handle(&mut self.handle, pos)?;
            self.volume.read(&mut self.handle, part)
        })
    }
}
