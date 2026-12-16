//! IOS transfers must not invalidate cache lines shared with caller data.

extern crate alloc;

use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};

pub const CACHE_LINE_BYTES: usize = 32;

/// Wraps a stack or static value with 32-byte cache-line alignment for IOS DMA.
#[repr(C, align(32))]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CacheAligned<T>(pub T);

impl<T> CacheAligned<T> {
    pub const fn new(value: T) -> Self {
        Self(value)
    }
}

impl<T> Deref for CacheAligned<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> DerefMut for CacheAligned<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Failure when allocating a cache-line aligned DMA buffer.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum BufferError {
    InvalidLength,
    OutOfMemory,
}

/// Heap-backed byte buffer whose base address is 32-byte aligned and whose
/// backing span covers full 32-byte cache lines to protect neighbor metadata.
#[derive(Debug)]
pub struct AlignedBuffer {
    storage: Vec<u8>,
    start: usize,
    len: usize,
    padded_len: usize,
}

impl AlignedBuffer {
    pub fn try_new(len: usize) -> Result<Self, BufferError> {
        let padded_len = if len == 0 {
            0
        } else {
            staging_length(len).ok_or(BufferError::InvalidLength)?
        };
        let capacity = if len == 0 {
            CACHE_LINE_BYTES
        } else {
            padded_len
                .checked_add(CACHE_LINE_BYTES - 1)
                .filter(|&bytes| bytes < isize::MAX as usize)
                .ok_or(BufferError::InvalidLength)?
        };
        let mut storage = Vec::new();
        storage
            .try_reserve_exact(capacity)
            .map_err(|_| BufferError::OutOfMemory)?;
        storage.resize(capacity, 0);
        let start = storage.as_ptr().align_offset(CACHE_LINE_BYTES);
        if start >= CACHE_LINE_BYTES || start + padded_len > storage.len() {
            return Err(BufferError::InvalidLength);
        }
        Ok(Self {
            storage,
            start,
            len,
            padded_len,
        })
    }

    pub fn from_slice(bytes: &[u8]) -> Result<Self, BufferError> {
        let mut buffer = Self::try_new(bytes.len())?;
        buffer.as_mut_slice().copy_from_slice(bytes);
        Ok(buffer)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn padded_len(&self) -> usize {
        self.padded_len
    }

    pub fn as_ptr(&self) -> *const u8 {
        self.as_slice().as_ptr()
    }

    pub fn as_mut_ptr(&mut self) -> *mut u8 {
        self.as_mut_slice().as_mut_ptr()
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.storage[self.start..self.start + self.len]
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.storage[self.start..self.start + self.len]
    }

    pub fn as_padded_slice(&self) -> &[u8] {
        &self.storage[self.start..self.start + self.padded_len]
    }

    pub fn as_padded_mut_slice(&mut self) -> &mut [u8] {
        &mut self.storage[self.start..self.start + self.padded_len]
    }

    pub fn into_vec(mut self) -> Vec<u8> {
        if self.start > 0 && self.len > 0 {
            self.storage
                .copy_within(self.start..self.start + self.len, 0);
        }
        self.storage.truncate(self.len);
        self.storage
    }
}

impl Deref for AlignedBuffer {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

impl DerefMut for AlignedBuffer {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.as_mut_slice()
    }
}

pub fn needs_staging(address: usize, length: usize) -> bool {
    length != 0
        && (!address.is_multiple_of(CACHE_LINE_BYTES) || !length.is_multiple_of(CACHE_LINE_BYTES))
}

/// Reserve complete cache lines, including the final partial line. Aligning
/// only the pointer lets allocator metadata share that final DMA cache line.
pub fn staging_length(length: usize) -> Option<usize> {
    if length == 0 {
        return None;
    }
    length
        .checked_add(CACHE_LINE_BYTES - 1)
        .map(|bytes| bytes & !(CACHE_LINE_BYTES - 1))
        .filter(|&bytes| bytes <= isize::MAX as usize)
}

/// A short read changes only its reported prefix. Errors, including IOS
/// replacement cancellation, transfer no bytes back to the caller.
pub fn read_prefix(result: i32, requested: u32) -> Option<usize> {
    let count = result.max(0) as u32;
    (count <= requested).then_some(count as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_copyback_and_reply_invalidation_are_bounded_by_the_request() {
        assert_eq!(read_prefix(-6, 8), Some(0));
        assert_eq!(read_prefix(0, 8), Some(0));
        assert_eq!(read_prefix(3, 8), Some(3));
        assert_eq!(read_prefix(8, 8), Some(8));
        assert_eq!(read_prefix(9, 8), None);
        assert_eq!(read_prefix(1, 0), None);
    }

    #[test]
    fn staging_reserves_the_entire_last_cache_line() {
        assert_eq!(staging_length(1), Some(32));
        assert_eq!(staging_length(5), Some(32));
        assert_eq!(staging_length(32), Some(32));
        assert_eq!(staging_length(36), Some(64));
        assert_eq!(staging_length(0), None);
        assert_eq!(staging_length(usize::MAX), None);
        assert_eq!(staging_length(isize::MAX as usize), None);
    }

    #[test]
    fn small_ios_output_preserves_a_dirty_neighbor_in_the_same_cache_line() {
        // Model RAM and a dirty CPU cache line. Invalidating a direct 8-byte
        // output would reload the entire line and lose the updated neighbor.
        let mut ram = [0u8; CACHE_LINE_BYTES];
        let mut cache = ram;
        cache[16] = 0xa5;
        let reply = 0x0001_0001_4842_4345u64.to_be_bytes();
        if needs_staging(0x8000_1000, reply.len()) {
            let mut staging_ram = [0u8; CACHE_LINE_BYTES];
            staging_ram[..reply.len()].copy_from_slice(&reply);
            cache[..reply.len()].copy_from_slice(&staging_ram[..reply.len()]);
        } else {
            ram[..reply.len()].copy_from_slice(&reply);
            cache = ram;
        }
        assert_eq!(&cache[..8], &reply);
        assert_eq!(cache[16], 0xa5);
    }

    #[test]
    fn only_complete_exclusive_cache_lines_can_be_transferred_directly() {
        assert!(!needs_staging(0x8000_1000, 0));
        assert!(!needs_staging(0x8000_1000, 64));
        assert!(needs_staging(0x8000_1004, 64));
        assert!(needs_staging(0x8000_1000, 30));
    }

    #[test]
    fn aligned_buffer_aligns_base_and_reserves_complete_cache_lines() {
        for len in [0, 1, 7, 30, 31, 32, 33, 64, 216, 4096] {
            let mut buf = AlignedBuffer::try_new(len).expect("allocation succeeds");
            assert_eq!(buf.len(), len);
            assert_eq!(buf.is_empty(), len == 0);
            assert_eq!((buf.as_ptr() as usize) % CACHE_LINE_BYTES, 0);
            assert_eq!((buf.as_mut_ptr() as usize) % CACHE_LINE_BYTES, 0);
            assert_eq!(buf.padded_len() % CACHE_LINE_BYTES, 0);
            assert!(buf.padded_len() >= len);
            assert!(!needs_staging(buf.as_ptr() as usize, buf.padded_len()));
            assert!(buf.as_padded_slice()[len..].iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn aligned_buffer_rejects_oversized_or_wrapping_lengths() {
        for len in [usize::MAX, isize::MAX as usize, (isize::MAX as usize) - 31] {
            assert_eq!(
                AlignedBuffer::try_new(len).unwrap_err(),
                BufferError::InvalidLength
            );
        }
    }

    #[test]
    fn aligned_buffer_from_slice_and_into_vec_preserve_payload() {
        let payload: Vec<u8> = (0..73u8)
            .map(|i| i.wrapping_mul(3).wrapping_add(1))
            .collect();
        let buf = AlignedBuffer::from_slice(&payload).expect("aligned copy");
        assert_eq!((buf.as_ptr() as usize) % CACHE_LINE_BYTES, 0);
        assert_eq!(buf.as_slice(), payload.as_slice());
        assert_eq!(buf.padded_len(), 96);
        assert_eq!(buf.into_vec(), payload);

        let empty = AlignedBuffer::from_slice(&[]).expect("empty aligned copy");
        assert_eq!((empty.as_ptr() as usize) % CACHE_LINE_BYTES, 0);
        assert!(empty.into_vec().is_empty());
    }

    #[test]
    fn cache_aligned_enforces_32_byte_alignment() {
        assert_eq!(core::mem::align_of::<CacheAligned<u32>>(), 32);
        assert_eq!(core::mem::align_of::<CacheAligned<u64>>(), 32);
        assert_eq!(core::mem::align_of::<CacheAligned<[u8; 30]>>(), 32);
        assert_eq!(core::mem::size_of::<CacheAligned<[u8; 30]>>(), 32);
        let value = CacheAligned::new(0x1234_5678u32);
        assert_eq!(((&value.0 as *const u32) as usize) % 32, 0);
        assert_eq!(*value, 0x1234_5678);
    }
}
