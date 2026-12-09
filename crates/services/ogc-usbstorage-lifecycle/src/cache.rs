//! Write-cache state for one managed USB transport.
//! The caller serializes writes, syncs and close with the transport lock.

use core::sync::atomic::{AtomicU32, Ordering};

pub struct WriteCache([AtomicU32; 8]);

impl Default for WriteCache {
    fn default() -> Self {
        Self::new()
    }
}

impl WriteCache {
    pub const fn new() -> Self {
        Self([const { AtomicU32::new(0) }; 8])
    }

    fn lun(&self, lun: u8) -> (&AtomicU32, u32) {
        (&self.0[usize::from(lun / 32)], 1 << (lun % 32))
    }

    /// Mark before submitting a write. An error can leave a partial write.
    pub fn note_write(&self, lun: u8) {
        let (word, bit) = self.lun(lun);
        word.fetch_or(bit, Ordering::Relaxed);
    }

    /// A raw CDB can change the cache even if its data direction is IN.
    pub fn note_opaque_command(&self) {
        for word in &self.0 {
            word.store(u32::MAX, Ordering::Relaxed);
        }
    }

    pub fn sync(&self, lun: u8, flush: impl FnOnce() -> i32) -> i32 {
        let result = flush();
        if result >= 0 {
            let (word, bit) = self.lun(lun);
            word.fetch_and(!bit, Ordering::Relaxed);
        }
        result
    }

    pub fn flush_if_needed(&self, lun: u8, flush: impl FnOnce() -> i32) -> i32 {
        let (word, bit) = self.lun(lun);
        if word.load(Ordering::Relaxed) & bit == 0 {
            return 0;
        }
        self.sync(lun, flush)
    }

    /// Call only after the old transport releases its handle.
    pub fn reset_after_close(&self) {
        for word in &self.0 {
            word.store(0, Ordering::Relaxed);
        }
    }
}
