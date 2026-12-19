//! Bounded, read-only selection of FAT candidates in a primary GPT.

const SECTOR_BYTES: usize = 512;
const MAX_ENTRIES: usize = 128;
const MIN_HEADER_BYTES: usize = 92;
const EFI_SYSTEM_GUID: [u8; 16] = [
    0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error<E> {
    Invalid,
    NoFatPartition,
    Read(E),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Partition {
    pub(crate) start: u32,
    pub(crate) end: u32,
}

impl Partition {
    /// The BPB uses physical LBAs; require it to fit inside the GPT entry.
    pub(crate) fn permits_fat_geometry(self, sector_bytes: u16, sectors: u32) -> bool {
        sector_bytes == SECTOR_BYTES as u16
            && sectors != 0
            && self
                .start
                .checked_add(sectors)
                .is_some_and(|end| end - 1 <= self.end)
    }

    fn overlaps(self, other: Self) -> bool {
        self.start <= other.end && other.start <= self.end
    }
}

/// Count of addressable LBAs declared by a signed protective MBR.
pub(crate) fn protective_sector_count(sector: &[u8]) -> Option<u64> {
    if sector.get(510..512) != Some(&[0x55, 0xaa]) {
        return None;
    }
    sector[446..510]
        .as_chunks::<16>()
        .0
        .iter()
        .find_map(|entry| {
            let sectors = le32(entry, 12);
            (entry[4] == 0xee && le32(entry, 8) == 1 && sectors != 0)
                .then_some(u64::from(sectors) + 1)
        })
}

pub(crate) fn find<T, E>(
    mbr: &[u8],
    physical_sectors: Option<u64>,
    mut read: impl FnMut(u32, &mut [u8; SECTOR_BYTES]) -> Result<(), E>,
    mut probe: impl FnMut(Partition) -> Option<T>,
) -> Result<T, Error<E>> {
    let limit = protective_sector_count(mbr).ok_or(Error::Invalid)?;
    let limit = physical_sectors.map_or(limit, |count| limit.min(count));
    if limit <= 2 {
        return Err(Error::Invalid);
    }

    let mut sector = [0; SECTOR_BYTES];
    read(1, &mut sector).map_err(Error::Read)?;
    let header = Header::parse(&mut sector, limit).ok_or(Error::Invalid)?;

    // Snapshot only valid ranges, not a whole untrusted table. Validate the
    // checksum before any candidate VBR or its filesystem is touched.
    let mut entries = [None; MAX_ENTRIES];
    let mut crc = !0;
    let per_sector = SECTOR_BYTES / header.entry_bytes;
    for (block, chunk) in entries[..header.count].chunks_mut(per_sector).enumerate() {
        read(header.table_start + block as u32, &mut sector).map_err(Error::Read)?;
        let contents = &sector[..chunk.len() * header.entry_bytes];
        crc = crc32_update(crc, contents);
        for (destination, entry) in chunk
            .iter_mut()
            .zip(contents.chunks_exact(header.entry_bytes))
        {
            let guid = &entry[..16];
            if guid.iter().all(|byte| *byte == 0) {
                continue;
            }
            let start = le64(entry, 32);
            let end = le64(entry, 40);
            if start < header.first || end < start || end > header.last {
                continue;
            }
            *destination = Some((
                Partition {
                    start: start as u32,
                    end: end as u32,
                },
                guid == EFI_SYSTEM_GUID,
            ));
        }
    }
    if !crc != header.table_crc {
        return Err(Error::Invalid);
    }

    for (index, entry) in entries[..header.count].iter().enumerate() {
        let Some((partition, false)) = *entry else {
            continue;
        };
        // Do not mount a volume that would overlap an EFI or another real
        // partition. An empty slot or malformed individual range can be skipped.
        if entries[..header.count]
            .iter()
            .enumerate()
            .any(|(other_index, other)| {
                other_index != index && other.is_some_and(|(other, _)| partition.overlaps(other))
            })
        {
            continue;
        }
        if let Some(volume) = probe(partition) {
            return Ok(volume);
        }
    }
    Err(Error::NoFatPartition)
}

struct Header {
    first: u64,
    last: u64,
    table_start: u32,
    entry_bytes: usize,
    count: usize,
    table_crc: u32,
}

impl Header {
    fn parse(sector: &mut [u8; SECTOR_BYTES], disk_sectors: u64) -> Option<Self> {
        if &sector[..8] != b"EFI PART"
            || le32(sector, 8) != 0x0001_0000
            || le32(sector, 20) != 0
            || le64(sector, 24) != 1
        {
            return None;
        }
        let size = le32(sector, 12) as usize;
        if !(MIN_HEADER_BYTES..=SECTOR_BYTES).contains(&size) {
            return None;
        }
        let header_crc = le32(sector, 16);
        sector[16..20].fill(0);
        if !crc32_update(!0, &sector[..size]) != header_crc {
            return None;
        }

        let backup = le64(sector, 32);
        let first = le64(sector, 40);
        let last = le64(sector, 48);
        let table_start = le64(sector, 72);
        let count = le32(sector, 80) as usize;
        let entry_bytes = le32(sector, 84) as usize;
        if !matches!(entry_bytes, 128 | 256 | 512) || !(1..=MAX_ENTRIES).contains(&count) {
            return None;
        }
        let table_sectors = (count * entry_bytes).div_ceil(SECTOR_BYTES) as u64;
        if table_start < 2
            || table_start.checked_add(table_sectors)? > first
            || first > last
            || last.checked_add(table_sectors)? >= backup
            || backup >= disk_sectors
            || backup > u64::from(u32::MAX)
        {
            return None;
        }
        Some(Self {
            first,
            last,
            table_start: table_start as u32,
            count,
            entry_bytes,
            table_crc: le32(sector, 88),
        })
    }
}

fn le32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn le64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

fn crc32_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISK_SECTORS: u32 = 2048;
    const USABLE_START: u32 = 34;
    const USABLE_END: u32 = 2000;
    const BASIC_DATA_GUID: [u8; 16] = [
        0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99,
        0xc7,
    ];

    struct Image {
        mbr: [u8; SECTOR_BYTES],
        header: [u8; SECTOR_BYTES],
        table: [[u8; SECTOR_BYTES]; 4],
        entry_size: usize,
        count: usize,
    }

    impl Image {
        fn new(entry_size: usize, count: usize) -> Self {
            let mut image = Self {
                mbr: [0; SECTOR_BYTES],
                header: [0; SECTOR_BYTES],
                table: [[0; SECTOR_BYTES]; 4],
                entry_size,
                count,
            };
            image.mbr[510..].copy_from_slice(&[0x55, 0xaa]);
            image.mbr[450] = 0xee;
            put32(&mut image.mbr, 454, 1);
            put32(&mut image.mbr, 458, DISK_SECTORS - 1);
            image.header[..8].copy_from_slice(b"EFI PART");
            put32(&mut image.header, 8, 0x0001_0000);
            put32(&mut image.header, 12, MIN_HEADER_BYTES as u32);
            put64(&mut image.header, 24, 1);
            put64(&mut image.header, 32, u64::from(DISK_SECTORS) - 1);
            put64(&mut image.header, 40, u64::from(USABLE_START));
            put64(&mut image.header, 48, u64::from(USABLE_END));
            put64(&mut image.header, 72, 2);
            put32(&mut image.header, 80, count as u32);
            put32(&mut image.header, 84, entry_size as u32);
            image
        }

        fn entry(&mut self, index: usize, guid: [u8; 16], start: u64, end: u64) {
            let offset = index * self.entry_size;
            let entry = &mut self.table[offset / SECTOR_BYTES][offset % SECTOR_BYTES..];
            entry[..16].copy_from_slice(&guid);
            put64(entry, 32, start);
            put64(entry, 40, end);
        }

        fn seal(&mut self) {
            let mut pending = self.count * self.entry_size;
            let mut crc = !0;
            for sector in &self.table {
                let count = pending.min(SECTOR_BYTES);
                crc = crc32_update(crc, &sector[..count]);
                pending -= count;
            }
            assert_eq!(pending, 0);
            put32(&mut self.header, 88, !crc);
            self.seal_header();
        }

        fn seal_header(&mut self) {
            put32(&mut self.header, 16, 0);
            let crc = !crc32_update(!0, &self.header[..MIN_HEADER_BYTES]);
            put32(&mut self.header, 16, crc);
        }

        fn read(&self, lba: u32, output: &mut [u8; SECTOR_BYTES]) -> Result<(), u32> {
            let bytes = match lba {
                1 => &self.header,
                2..=5 => &self.table[lba as usize - 2],
                _ => return Err(lba),
            };
            *output = *bytes;
            Ok(())
        }

        fn find<T>(
            &self,
            count: Option<u64>,
            probe: impl FnMut(Partition) -> Option<T>,
        ) -> Result<T, Error<u32>> {
            find(
                &self.mbr,
                count,
                |lba, output| self.read(lba, output),
                probe,
            )
        }
    }

    fn put32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn put64(bytes: &mut [u8], offset: usize, value: u64) {
        bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn crc32_matches_an_independent_standard_vector() {
        assert_eq!(!crc32_update(!0, b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn chooses_first_fat_data_volume_and_skips_efi_malformed_and_empty_entries() {
        let mut image = Image::new(128, 8);
        image.entry(0, EFI_SYSTEM_GUID, 34, 97);
        image.entry(1, BASIC_DATA_GUID, 0x1_0000_0064, 120);
        image.entry(2, BASIC_DATA_GUID, 105, 104);
        image.entry(3, BASIC_DATA_GUID, 98, 120); // Not FAT.
        // Entry 4 stays empty at the start of the second table sector.
        image.entry(5, BASIC_DATA_GUID, 121, 400);
        image.entry(6, BASIC_DATA_GUID, 450, 520); // Also FAT, but later.
        image.entry(7, BASIC_DATA_GUID, 540, 0x1_0000_0300);
        image.seal();

        let mut probed = 0;
        let result = image.find(None, |partition| {
            probed += 1;
            match partition.start {
                98 => None,
                121 | 450 => Some(partition.start),
                _ => panic!("invalid, empty or EFI entry was probed"),
            }
        });
        assert_eq!(probed, 2);
        assert_eq!(result, Ok(121));
    }

    #[test]
    fn handles_supported_entry_sizes_and_checks_only_the_defined_table_bytes() {
        for size in [128, 256, 512] {
            let mut image = Image::new(size, 3);
            image.entry(2, BASIC_DATA_GUID, 200, 700);
            image.seal();
            let offset = 3 * size;
            if offset % SECTOR_BYTES != 0 {
                image.table[offset / SECTOR_BYTES][offset % SECTOR_BYTES] = 0xff;
            }
            assert_eq!(
                image.find(None, Some),
                Ok(Partition {
                    start: 200,
                    end: 700
                })
            );
        }
    }

    #[test]
    fn refuses_bad_crc_or_invalid_disk_bounds_without_probing_a_volume() {
        let not_probed = |_| -> Option<()> { panic!("corrupt GPT must never probe a partition") };
        let mut image = Image::new(128, 4);
        image.entry(0, BASIC_DATA_GUID, 34, 100);
        image.seal();

        assert_eq!(image.find(Some(1024), not_probed), Err(Error::Invalid));
        image.header[52] ^= 1;
        assert_eq!(image.find(None, not_probed), Err(Error::Invalid));
        image.header[52] ^= 1;
        image.table[0][17] ^= 1;
        assert_eq!(image.find(None, not_probed), Err(Error::Invalid));
        image.table[0][17] ^= 1;
        image.mbr[450] = 0x0c;
        assert_eq!(image.find(None, not_probed), Err(Error::Invalid));
    }

    #[test]
    fn refuses_unsafe_table_geometry_and_propagates_io_failure() {
        for (offset, value) in [(80, 129), (84, 192), (72, 34), (72, u32::MAX)] {
            let mut image = Image::new(128, 8);
            image.seal();
            put32(&mut image.header, offset, value);
            image.seal_header();
            assert_eq!(image.find(None, Some), Err(Error::Invalid));
        }
        let mut image = Image::new(128, 4);
        image.seal();
        assert_eq!(
            find(
                &image.mbr,
                None,
                |lba, out| if lba == 2 {
                    Err(2)
                } else {
                    image.read(lba, out)
                },
                Some
            ),
            Err(Error::Read(2))
        );
    }

    #[test]
    fn rejects_volume_overlap_and_checks_bpb_sector_units_and_extent() {
        let mut image = Image::new(128, 4);
        image.entry(0, EFI_SYSTEM_GUID, 34, 99);
        image.entry(1, BASIC_DATA_GUID, 99, 199);
        image.entry(2, BASIC_DATA_GUID, 200, 299);
        image.seal();
        let selected = image.find(None, Some).unwrap();
        assert_eq!(
            selected,
            Partition {
                start: 200,
                end: 299
            }
        );
        assert!(selected.permits_fat_geometry(512, 100));
        assert!(!selected.permits_fat_geometry(512, 101));
        assert!(!selected.permits_fat_geometry(512, 0));
        assert!(!selected.permits_fat_geometry(4096, 100));
        assert!(!selected.permits_fat_geometry(512, u32::MAX));
        assert_eq!(image.find(None, |_| None::<()>), Err(Error::NoFatPartition));
    }
}
