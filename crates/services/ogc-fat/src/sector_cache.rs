//! Clean mount-local sector cache. Writes invalidate sectors before doing I/O.
extern crate alloc;
use alloc::vec::Vec;

const MAX_CACHE_BYTES: usize = 64 * 1024;

pub(crate) struct SectorCache<const SLOTS: usize = 1> {
    tags: [Option<u32>; SLOTS],
    bytes: Vec<u8>,
    sector_size: usize,
}

impl<const SLOTS: usize> Default for SectorCache<SLOTS> {
    fn default() -> Self {
        Self {
            tags: [None; SLOTS],
            bytes: Vec::new(),
            sector_size: 0,
        }
    }
}

impl<const SLOTS: usize> SectorCache<SLOTS> {
    fn slot(&self, sector: u32) -> Option<usize> {
        (self.sector_size != 0 && !self.bytes.is_empty())
            .then(|| sector as usize % (self.bytes.len() / self.sector_size))
    }

    pub(crate) fn invalidate(&mut self, sector: u32) {
        if let Some(slot) = self.slot(sector)
            && self.tags[slot] == Some(sector)
        {
            self.tags[slot] = None;
        }
    }

    pub(crate) fn read<E>(
        &mut self,
        sector: u32,
        output: &mut [u8],
        read: impl FnOnce(&mut [u8]) -> Result<(), E>,
    ) -> Result<(), E> {
        if output.is_empty() || output.len() > MAX_CACHE_BYTES || SLOTS == 0 {
            return read(output);
        }
        if output.len() != self.sector_size {
            self.tags.fill(None);
            self.bytes.clear();
            let size = output.len();
            let slots = SLOTS.min(MAX_CACHE_BYTES / size);
            // Optional cache: allocation failure falls back to ordinary reads.
            if self.bytes.try_reserve_exact(slots * size).is_err() {
                self.sector_size = 0;
                return read(output);
            }
            self.bytes.resize(slots * size, 0);
            self.sector_size = size;
        }
        let Some(slot) = self.slot(sector) else {
            return read(output);
        };
        let offset = slot * self.sector_size;
        let entry = &mut self.bytes[offset..offset + self.sector_size];
        if self.tags[slot] == Some(sector) {
            output.copy_from_slice(entry);
            return Ok(());
        }
        self.tags[slot] = None;
        read(output)?;
        entry.copy_from_slice(output);
        self.tags[slot] = Some(sector);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequential_fat_entries_read_one_real_sector_then_writes_force_reload() {
        let mut cache = SectorCache::<1>::default();
        let mut output = [0; 512];
        let mut reads = 0;
        for _ in 0..128 {
            cache
                .read(10, &mut output, |bytes| {
                    reads += 1;
                    bytes.fill(0xa5);
                    Ok::<_, i32>(())
                })
                .unwrap();
            assert_eq!(output, [0xa5; 512]);
        }
        assert_eq!(reads, 1);
        cache.invalidate(10);
        cache
            .read(10, &mut output, |bytes| {
                reads += 1;
                bytes.fill(0x51);
                Ok::<_, i32>(())
            })
            .unwrap();
        assert_eq!(reads, 2);
        assert_eq!(output, [0x51; 512]);
    }
    #[test]
    fn failure_never_publishes_partial_sector_data() {
        let mut cache = SectorCache::<1>::default();
        let mut output = [0; 512];
        assert_eq!(
            cache.read(10, &mut output, |bytes| {
                bytes.fill(0xee);
                Err(-7)
            }),
            Err(-7)
        );
        cache
            .read(10, &mut output, |bytes| {
                bytes.fill(0x26);
                Ok::<_, i32>(())
            })
            .unwrap();
        assert_eq!(output, [0x26; 512]);
    }
    #[test]
    fn directory_cache_keeps_neighbors_and_invalidates_only_the_written_sector() {
        let mut cache = SectorCache::<128>::default();
        let mut data = [0; 512];
        let mut read = |out: &mut [u8]| {
            out.fill(17);
            Ok::<_, ()>(())
        };
        for sector in 0..66 {
            cache.read(sector, &mut data, &mut read).unwrap();
        }
        for sector in 0..66 {
            cache.read(sector, &mut data, |_| Err(())).unwrap();
            assert_eq!(data[0], 17);
        }
        cache.invalidate(64);
        assert_eq!(cache.read(64, &mut data, |_| Err(())), Err(()));
        assert_eq!(cache.read(65, &mut data, |_| Err(())), Ok(()));
        cache.read(128, &mut data, &mut read).unwrap();
        assert_eq!(cache.read(0, &mut data, |_| Err(())), Err(()));
        assert_eq!(cache.bytes.len(), MAX_CACHE_BYTES);
    }

    #[test]
    fn different_sector_or_sector_size_requires_new_io() {
        let mut cache = SectorCache::<1>::default();
        cache.read(1, &mut [0; 512], |_| Ok::<_, i32>(())).unwrap();
        assert_eq!(cache.read(2, &mut [0; 512], |_| Err(-1)), Err(-1));
        cache.read(1, &mut [0; 512], |_| Ok::<_, i32>(())).unwrap();
        assert_eq!(cache.read(1, &mut [0; 1024], |_| Err(-2)), Err(-2));
    }
}
