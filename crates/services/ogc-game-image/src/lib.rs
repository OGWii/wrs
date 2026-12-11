#![no_std]
#![forbid(unsafe_code)]

//! Allocation-free read-only byte access to raw game images. This is not a
//! filesystem, WBFS/compressed image decoder, or disc boot validator.

use core::convert::Infallible;

/// A failure reading a byte range.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadError<E> {
    /// The underlying reader returned an error.
    Source(E),
    /// Adding offsets or segment lengths exceeded the 64-bit address space.
    Overflow,
    /// The requested range lies outside the reported image length.
    OutOfBounds,
    /// The reader stopped making progress before completing the request.
    UnexpectedEof,
    /// The reader reported writing more bytes than the supplied slice.
    InvalidReadCount,
}

/// A read-only byte source. Implementations may internally seek and update
/// caches. Length must stay fixed while a source is used in a split image.
/// The returned byte count describes the initialized prefix of the output.
/// A short nonzero count is allowed, and zero signals EOF (or an empty slice).
pub trait ReadAt {
    /// The transport's own error type.
    type Error;

    /// Report the known byte length, without changing the read position.
    fn len(&self) -> u64;

    /// Report whether the source is empty.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Read up to `output.len()` bytes. Offsets at or past EOF return zero.
    fn read_at(&mut self, offset: u64, output: &mut [u8]) -> Result<usize, ReadError<Self::Error>>;
}

fn bounded_read_len(len: u64, offset: u64, requested: usize) -> usize {
    requested.min(usize::try_from(len.saturating_sub(offset)).unwrap_or(usize::MAX))
}

fn end_of<E>(offset: u64, count: usize) -> Result<u64, ReadError<E>> {
    let count = u64::try_from(count).map_err(|_| ReadError::Overflow)?;
    offset.checked_add(count).ok_or(ReadError::Overflow)
}

/// Read every requested byte or report an error. The output can be partly
/// filled on a transport failure; do not use it unless the result is `Ok`.
pub fn read_exact_at<R: ReadAt + ?Sized>(
    source: &mut R,
    mut offset: u64,
    mut output: &mut [u8],
) -> Result<(), ReadError<R::Error>> {
    if end_of(offset, output.len())? > source.len() {
        return Err(ReadError::OutOfBounds);
    }
    while !output.is_empty() {
        let count = source.read_at(offset, output)?;
        if count == 0 {
            return Err(ReadError::UnexpectedEof);
        }
        if count > output.len() {
            return Err(ReadError::InvalidReadCount);
        }
        offset = end_of(offset, count)?;
        output = &mut output[count..];
    }
    Ok(())
}

impl ReadAt for &[u8] {
    type Error = Infallible;

    fn len(&self) -> u64 {
        (*self).len() as u64
    }

    fn read_at(&mut self, offset: u64, output: &mut [u8]) -> Result<usize, ReadError<Infallible>> {
        let Some(bytes) = usize::try_from(offset)
            .ok()
            .and_then(|start| self.get(start..))
        else {
            return Ok(0);
        };
        let count = bytes.len().min(output.len());
        output[..count].copy_from_slice(&bytes[..count]);
        Ok(count)
    }
}

impl<R: ReadAt + ?Sized> ReadAt for &mut R {
    type Error = R::Error;

    fn len(&self) -> u64 {
        (**self).len()
    }

    fn read_at(&mut self, offset: u64, output: &mut [u8]) -> Result<usize, ReadError<Self::Error>> {
        (**self).read_at(offset, output)
    }
}

/// A contiguous image assembled from already-open sources. Supply segments
/// in logical byte order. This type does not discover filenames or guess order.
pub struct SplitImage<'a, R> {
    segments: &'a mut [R],
    len: u64,
}

impl<'a, R: ReadAt> SplitImage<'a, R> {
    /// Validate that the cumulative length fits in `u64`.
    pub fn new(segments: &'a mut [R]) -> Result<Self, ReadError<R::Error>> {
        let len = segments.iter().try_fold(0u64, |sum, segment| {
            sum.checked_add(segment.len()).ok_or(ReadError::Overflow)
        })?;
        Ok(Self { segments, len })
    }
}

impl<R: ReadAt> ReadAt for SplitImage<'_, R> {
    type Error = R::Error;

    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(
        &mut self,
        mut offset: u64,
        output: &mut [u8],
    ) -> Result<usize, ReadError<Self::Error>> {
        let count = bounded_read_len(self.len, offset, output.len());
        if count == 0 {
            return Ok(0);
        }

        let mut remaining = &mut output[..count];
        for segment in self.segments.iter_mut() {
            let length = segment.len();
            if offset >= length {
                offset -= length;
                continue;
            }
            let available = usize::try_from(length - offset).unwrap_or(usize::MAX);
            let (chunk, rest) = remaining.split_at_mut(remaining.len().min(available));
            read_exact_at(segment, offset, chunk)?;
            if rest.is_empty() {
                return Ok(count);
            }
            remaining = rest;
            offset = 0;
        }
        // Only reachable if a segment broke the fixed-length contract.
        Err(ReadError::UnexpectedEof)
    }
}

/// Magic bytes at offset `0x1c` in a raw GameCube disc.
pub const GAMECUBE_MAGIC: u32 = 0xc233_9f3d;
/// Required prefix length for the disc identifier and GameCube magic.
pub const GAMECUBE_HEADER_LEN: usize = 0x20;

/// A GameCube disc prefix could not be read or recognized.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HeaderError<E> {
    /// An image access error.
    Read(ReadError<E>),
    /// The GameCube identifier at offset `0x1c` does not match.
    BadMagic,
}

/// Fixed identifying fields of a raw GameCube disc. Raw IDs are preserved
/// byte-for-byte because they need not be UTF-8. A recognized header does
/// not validate the rest of the image or imply that it can boot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GameCubeHeader {
    /// Four game-code bytes followed by two maker-code bytes.
    pub id: [u8; 6],
    /// Zero-based disc number as recorded by the disc.
    pub disc_number: u8,
    /// On-disc revision.
    pub revision: u8,
    /// Raw audio-streaming flag.
    pub streaming_flag: u8,
    /// Raw audio streaming buffer-size field.
    pub streaming_buffer_size: u8,
}

impl GameCubeHeader {
    /// Read the fixed prefix from byte zero and check its big-endian magic.
    pub fn read<R: ReadAt + ?Sized>(source: &mut R) -> Result<Self, HeaderError<R::Error>> {
        let mut prefix = [0u8; GAMECUBE_HEADER_LEN];
        read_exact_at(source, 0, &mut prefix).map_err(HeaderError::Read)?;
        if u32::from_be_bytes([prefix[28], prefix[29], prefix[30], prefix[31]]) != GAMECUBE_MAGIC {
            return Err(HeaderError::BadMagic);
        }
        let mut id = [0; 6];
        id.copy_from_slice(&prefix[..6]);
        Ok(Self {
            id,
            disc_number: prefix[6],
            revision: prefix[7],
            streaming_flag: prefix[8],
            streaming_buffer_size: prefix[9],
        })
    }
}

#[cfg(all(target_arch = "powerpc", any(feature = "blockfs", feature = "fat")))]
mod mounted;
#[cfg(all(target_arch = "powerpc", feature = "blockfs"))]
pub use mounted::BlockFsImage;
#[cfg(all(target_arch = "powerpc", feature = "fat"))]
pub use mounted::FatImage;

#[cfg(all(target_arch = "powerpc", feature = "blockfs"))]
mod usb;
#[cfg(all(target_arch = "powerpc", feature = "blockfs"))]
pub use usb::UsbExfatImage;

// Unlike the global mounted adapters, session-bound reads must verify
// the current medium even at EOF and for an empty output buffer.
#[cfg(any(test, all(target_arch = "powerpc", feature = "blockfs")))]
fn read_session<E>(
    len: u64,
    offset: u64,
    output: &mut [u8],
    read: impl FnOnce(u64, &mut [u8]) -> Result<usize, E>,
) -> Result<usize, ReadError<E>> {
    let limit = bounded_read_len(len, offset, output.len());
    let count = read(offset, &mut output[..limit]).map_err(ReadError::Source)?;
    match count {
        0 if limit != 0 => Err(ReadError::UnexpectedEof),
        n if n > limit => Err(ReadError::InvalidReadCount),
        n => Ok(n),
    }
}

#[cfg(test)]
mod usb_tests;
