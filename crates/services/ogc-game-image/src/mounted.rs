use crate::{ReadAt, ReadError, bounded_read_len};

fn read_mounted<F, E>(
    file: &mut F,
    len: u64,
    offset: u64,
    output: &mut [u8],
    position: impl FnOnce(&F) -> u64,
    seek: impl FnOnce(&mut F, u64) -> Result<(), ReadError<E>>,
    read: impl FnOnce(&mut F, &mut [u8]) -> Result<usize, E>,
) -> Result<usize, ReadError<E>> {
    let count = bounded_read_len(len, offset, output.len());
    if count == 0 {
        return Ok(0);
    }
    if position(file) != offset {
        seek(file, offset)?;
    }
    read(file, &mut output[..count]).map_err(ReadError::Source)
}

/// Read-only adapter for the SDK's mounted exFAT backend. Open and mount
/// policy stay in the application. Do not modify the image while it is open.
#[cfg(feature = "blockfs")]
pub struct BlockFsImage {
    file: ogc_blockfs::File,
    len: u64,
}

#[cfg(feature = "blockfs")]
impl BlockFsImage {
    /// Open an image on an already-mounted exFAT volume, for reading only.
    pub fn open(path: &str) -> Result<Self, ogc_blockfs::Error> {
        let mut file = ogc_blockfs::open(path)?;
        let len = file.len()?;
        Ok(Self { file, len })
    }
}

#[cfg(feature = "blockfs")]
impl ReadAt for BlockFsImage {
    type Error = ogc_blockfs::Error;

    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, output: &mut [u8]) -> Result<usize, ReadError<Self::Error>> {
        read_mounted(
            &mut self.file,
            self.len,
            offset,
            output,
            ogc_blockfs::File::position,
            |file, position| file.seek(position).map_err(ReadError::Source),
            ogc_blockfs::File::read,
        )
    }
}

/// Read-only adapter for the SDK's mounted FAT backend, including SD and USB
/// devices already mounted by the caller. Do not modify the image while open.
#[cfg(feature = "fat")]
pub struct FatImage {
    file: ogc_fat::FatFile,
}

#[cfg(feature = "fat")]
impl FatImage {
    /// Open an image from an already-mounted FAT device, without write access.
    pub fn open(path: &core::ffi::CStr) -> Result<Self, ogc_fat::FatError> {
        Ok(Self {
            file: ogc_fat::FatFile::open(path)?,
        })
    }
}

#[cfg(feature = "fat")]
impl ReadAt for FatImage {
    type Error = ogc_fat::FatError;

    fn len(&self) -> u64 {
        u64::from(self.file.len())
    }

    fn read_at(&mut self, offset: u64, output: &mut [u8]) -> Result<usize, ReadError<Self::Error>> {
        let len = self.len();
        read_mounted(
            &mut self.file,
            len,
            offset,
            output,
            |file| u64::from(file.position()),
            |file, position| {
                let position = u32::try_from(position).map_err(|_| ReadError::Overflow)?;
                file.seek_checked(position).map_err(ReadError::Source)
            },
            ogc_fat::FatFile::read,
        )
    }
}
