//! FAT32 FSInfo is advisory. Persist a safe unknown count without walking FAT.
const UNKNOWN: u32 = u32::MAX;
const LEAD: usize = 0x000;
const STRUCT: usize = 0x1e4;
const FREE: usize = 0x1e8;
const NEXT: usize = 0x1ec;
const TRAIL: usize = 0x1fc;

fn word(sector: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(sector[offset..offset + 4].try_into().unwrap())
}

fn set_word(sector: &mut [u8], offset: usize, value: u32) {
    sector[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn valid_hint(hint: u32, cluster_count: u32) -> bool {
    (2..=cluster_count.saturating_add(1)).contains(&hint)
}

/// Zero BPB offset is tolerated as historical sector 1 only if it is reserved.
pub(crate) fn reserved_sector(offset: u16, reserved: u16) -> Option<u16> {
    let offset = if offset == 0 { 1 } else { offset };
    (offset != u16::MAX && offset < reserved).then_some(offset)
}

#[derive(Default)]
pub(crate) struct FsInfo {
    dirty: bool,
}

impl FsInfo {
    pub(crate) fn load(&mut self, sector: &[u8], cluster_count: u32) -> Option<u32> {
        if word(sector, LEAD) != 0x4161_5252
            || word(sector, STRUCT) != 0x6141_7272
            || word(sector, TRAIL) != 0xaa55_0000
        {
            self.dirty = true;
            return None;
        }
        let free = word(sector, FREE);
        let hint = word(sector, NEXT);
        self.dirty = (free != UNKNOWN && free > cluster_count)
            || (hint != UNKNOWN && !valid_hint(hint, cluster_count));
        valid_hint(hint, cluster_count).then_some(hint)
    }

    pub(crate) fn fat_entry_about_to_change(&mut self, existing: u32, value: u32) {
        self.dirty |= ((existing & 0x0fff_ffff) == 0) != ((value & 0x0fff_ffff) == 0);
    }

    /// Keep dirty state on either sector I/O or subsequent transport-flush
    /// failure. The IO closure must preserve the rest of the logical sector.
    pub(crate) fn finish<E>(
        &mut self,
        next_hint: u32,
        cluster_count: u32,
        can_write: bool,
        update: impl FnOnce(&dyn Fn(&mut [u8])) -> Result<(), E>,
        flush: impl FnOnce() -> Result<(), E>,
    ) -> Result<(), E> {
        if self.dirty && can_write {
            update(&|sector| {
                set_word(sector, LEAD, 0x4161_5252);
                set_word(sector, STRUCT, 0x6141_7272);
                set_word(sector, FREE, UNKNOWN);
                set_word(
                    sector,
                    NEXT,
                    if valid_hint(next_hint, cluster_count) {
                        next_hint
                    } else {
                        UNKNOWN
                    },
                );
                set_word(sector, TRAIL, 0xaa55_0000);
            })?;
            flush()?;
            self.dirty = false;
            return Ok(());
        }
        flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fsinfo_valid_zero_and_unknown_are_clean_and_reserved_bounds_are_checked() {
        let mut sector = [0u8; 512];
        let mut state = FsInfo::default();
        assert_eq!(state.load(&sector, 900), None);
        assert!(state.dirty);
        state
            .finish(
                5,
                900,
                true,
                |encode| {
                    encode(&mut sector);
                    Ok::<_, i32>(())
                },
                || Ok(()),
            )
            .unwrap();
        assert_eq!(word(&sector, FREE), UNKNOWN);
        assert_eq!(FsInfo::default().load(&sector, 900), Some(5));
        set_word(&mut sector, FREE, 0);
        assert_eq!(state.load(&sector, 900), Some(5));
        assert!(!state.dirty);
        assert_eq!(reserved_sector(0, 16), Some(1));
        assert_eq!(reserved_sector(0, 1), None);
        assert_eq!(reserved_sector(16, 16), None);
        assert_eq!(reserved_sector(0xffff, 32), None);
    }

    #[test]
    fn fsinfo_dirty_only_preserves_unrelated_bytes_and_retries_write_and_flush() {
        let mut state = FsInfo::default();
        state.fat_entry_about_to_change(3, 4);
        state
            .finish(
                0,
                8,
                true,
                |_| panic!("link-only update"),
                || Ok::<_, i32>(()),
            )
            .unwrap();
        state.fat_entry_about_to_change(0x4000_0000, 9);
        assert_eq!(
            state.finish(7, 8, true, |_| Err(1), || panic!("flush after write error")),
            Err(1)
        );
        let mut sector = [0xcc; 4096];
        assert_eq!(
            state.finish(
                99,
                8,
                true,
                |encode| {
                    encode(&mut sector);
                    assert_eq!(word(&sector, FREE), UNKNOWN);
                    assert_eq!(word(&sector, NEXT), UNKNOWN);
                    assert_eq!(sector[512..], [0xcc; 3584]);
                    Ok(())
                },
                || Err(2)
            ),
            Err(2)
        );
        state
            .finish(
                5,
                8,
                false,
                |_| panic!("read-only or absent"),
                || Ok::<_, i32>(()),
            )
            .unwrap();
        assert!(state.dirty);
        state
            .finish(
                5,
                8,
                true,
                |encode| {
                    encode(&mut sector);
                    Ok::<_, i32>(())
                },
                || Ok(()),
            )
            .unwrap();
        assert_eq!(word(&sector, NEXT), 5);
        state
            .finish(
                0,
                8,
                true,
                |_| panic!("clean teardown must not write"),
                || Ok::<_, i32>(()),
            )
            .unwrap();
        state.fat_entry_about_to_change(9, 0);
        assert!(state.dirty);
    }
}
