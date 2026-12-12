//! Locate standard exFAT on sector-zero, primary MBR, or GPT media.

use crate::Error;

use super::boot::{Geometry, read_boot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Read,
    Recover,
    Write,
}

pub(crate) fn locate(
    sectors: u64,
    scratch: &mut [u8],
    read: &mut impl FnMut(u64, &mut [u8]) -> Result<(), Error>,
    mode: Mode,
) -> Result<(u64, Geometry), Error> {
    if sectors < 24 || !matches!(scratch.len(), 512 | 1024 | 2048 | 4096) {
        return Err(Error::InvalidBoot);
    }
    read(0, scratch)?;
    if is_exfat(scratch) {
        return checked_volume(0, sectors, scratch, read, mode);
    }
    if mode == Mode::Recover {
        let mut first = [0; 512];
        first.copy_from_slice(&scratch[..512]);
        read(12, scratch)?;
        if is_exfat(scratch) {
            return checked_volume(0, sectors, scratch, read, mode);
        }
        scratch[..512].copy_from_slice(&first);
    }
    if scratch[510..512] != [0x55, 0xaa] {
        return Err(Error::NotFound);
    }
    let mut entries = [0; 64];
    entries.copy_from_slice(&scratch[446..510]);
    if entries
        .as_chunks::<16>()
        .0
        .iter()
        .any(|entry| entry[4] == 0xee)
    {
        let volume = gpt(sectors, scratch, read, mode)?;
        if mode == Mode::Write {
            // Do not opt into writes on a newly supported layout.
            return Err(Error::ReadOnly);
        }
        return Ok(volume);
    }
    for entry in entries.as_chunks::<16>().0 {
        if entry[4] != 0x07 {
            continue;
        }
        let start = mbr_word(entry, 8);
        let length = mbr_word(entry, 12);
        if start == 0 || length == 0 || start + length > sectors {
            return Err(Error::InvalidBoot);
        }
        if let Some(volume) = candidate(start, length, scratch, read, mode)? {
            return Ok(volume);
        }
    }
    Err(Error::NotFound)
}

fn candidate(
    start: u64,
    sectors: u64,
    scratch: &mut [u8],
    read: &mut impl FnMut(u64, &mut [u8]) -> Result<(), Error>,
    mode: Mode,
) -> Result<Option<(u64, Geometry)>, Error> {
    if sectors < 24 {
        return Ok(None);
    }
    read(start, scratch)?;
    if !is_exfat(scratch) {
        if mode != Mode::Recover {
            return Ok(None);
        }
        read(start + 12, scratch)?;
        if !is_exfat(scratch) {
            return Ok(None);
        }
    }
    checked_volume(start, sectors, scratch, read, mode).map(Some)
}

fn checked_volume(
    start: u64,
    sectors: u64,
    scratch: &mut [u8],
    read: &mut impl FnMut(u64, &mut [u8]) -> Result<(), Error>,
    mode: Mode,
) -> Result<(u64, Geometry), Error> {
    let main = read_boot(start, sectors, scratch, read);
    let backup = read_boot(start + 12, sectors, scratch, read);
    match (main, backup) {
        (Ok(main), Ok(backup)) if main == backup => Ok((start, main.geometry)),
        (Ok(main), Err(Error::InvalidBoot)) | (Err(Error::InvalidBoot), Ok(main))
            if mode == Mode::Recover =>
        {
            Ok((start, main.geometry))
        }
        // Invalid metadata must not hide an error reading the other copy.
        (Err(Error::InvalidBoot), Err(error)) => Err(error),
        (Err(error), _) | (_, Err(error)) => Err(error),
        _ => Err(Error::InvalidBoot),
    }
}

// Microsoft Basic Data, in on-disk GUID byte order.
const BASIC_DATA: [u8; 16] = [
    0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7,
];

// Linux filesystem data, also used when the partitioner leaves that default.
const LINUX_DATA: [u8; 16] = [
    0xaf, 0x3d, 0xc6, 0x0f, 0x83, 0x84, 0x72, 0x47, 0x8e, 0x79, 0x3d, 0x69, 0xd8, 0x47, 0x7d, 0xe4,
];

fn le64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

fn crc32(mut crc: u32, bytes: &[u8]) -> u32 {
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    crc
}

fn gpt(
    sectors: u64,
    scratch: &mut [u8],
    read: &mut impl FnMut(u64, &mut [u8]) -> Result<(), Error>,
    mode: Mode,
) -> Result<(u64, Geometry), Error> {
    read(1, scratch)?;
    let header_len = mbr_word(scratch, 12) as usize;
    if &scratch[..8] != b"EFI PART"
        || mbr_word(scratch, 8) != 0x0001_0000
        || !(92..=scratch.len()).contains(&header_len)
        || le64(scratch, 24) != 1
        || le64(scratch, 32) != sectors - 1
    {
        return Err(Error::InvalidBoot);
    }
    let header_crc = mbr_word(scratch, 16) as u32;
    scratch[16..20].fill(0);
    if !crc32(!0, &scratch[..header_len]) != header_crc {
        return Err(Error::InvalidBoot);
    }
    let first = le64(scratch, 40);
    let last = le64(scratch, 48);
    let table = le64(scratch, 72);
    let count = mbr_word(scratch, 80);
    let size = mbr_word(scratch, 84);
    let expected_crc = mbr_word(scratch, 88) as u32;
    let width = scratch.len() as u64;
    // Bound foreground probe time; cover the standard 128-entry table and larger tables.
    if count == 0 || count > 4096 || size < 128 || size > width || !size.is_power_of_two() {
        return Err(Error::Unsupported);
    }
    let bytes = count * size;
    let blocks = bytes.div_ceil(width);
    if table < 2
        || table.checked_add(blocks).is_none_or(|end| end > first)
        || first > last
        || last >= sectors - 1
    {
        return Err(Error::InvalidBoot);
    }
    let mut crc = !0;
    let mut entries = alloc::vec::Vec::new();
    for block in 0..blocks {
        read(table + block, scratch)?;
        let part = &scratch[..(bytes - block * width).min(width) as usize];
        crc = crc32(crc, part);
        for entry in part.chunks_exact(size as usize) {
            if entry[..16] == BASIC_DATA || entry[..16] == LINUX_DATA {
                let start = le64(entry, 32);
                let end = le64(entry, 40);
                if start < first || end > last || start > end {
                    return Err(Error::InvalidBoot);
                }
                entries.push((start, end - start + 1));
            }
        }
    }
    if !crc != expected_crc {
        return Err(Error::InvalidBoot);
    }
    for (start, length) in entries {
        if let Some(volume) = candidate(start, length, scratch, read, mode)? {
            return Ok(volume);
        }
    }
    Err(Error::NotFound)
}

fn is_exfat(boot: &[u8]) -> bool {
    boot[3..11] == *b"EXFAT   "
}

fn mbr_word(entry: &[u8], offset: usize) -> u64 {
    u32::from_le_bytes(
        entry[offset..offset + 4]
            .try_into()
            .expect("MBR field length"),
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::super::boot::tests::boot_region;
    use super::*;

    #[test]
    fn test_locate_bounds_mbr_and_checks_backup() {
        let region = boot_region();
        let mut mbr = [0; 512];
        mbr[450] = 0x07;
        mbr[454..458].copy_from_slice(&2048u32.to_le_bytes());
        mbr[458..462].copy_from_slice(&4096u32.to_le_bytes());
        mbr[510..].copy_from_slice(&[0x55, 0xaa]);
        let mut scratch = [0; 512];

        let mut run = |length, bad_backup| {
            locate(
                length,
                &mut scratch,
                &mut |lba, out| {
                    if lba == 0 {
                        out.copy_from_slice(&mbr);
                    } else {
                        out.copy_from_slice(&region[((lba - 2048) % 12) as usize]);
                        if bad_backup && lba == 2071 {
                            out[511] ^= 1;
                        }
                    }
                    Ok::<(), Error>(())
                },
                Mode::Write,
            )
        };
        assert_eq!(run(6144, false).unwrap().0, 2048);
        assert_eq!(run(6143, false), Err(Error::InvalidBoot));
        assert_eq!(run(6144, true), Err(Error::InvalidBoot));
    }

    #[test]
    fn valid_boot_copies_must_agree_on_partition_offset_and_fat_length() {
        // 3966 clusters plus two FAT entries fit in exactly 31 sectors.
        // A 32nd FAT sector can replace the alignment gap before sector 56.
        let copy = |offset: u64, length: u32, checksum: u32| {
            let mut region = boot_region();
            region[0][64..72].copy_from_slice(&offset.to_le_bytes());
            region[0][72..80].copy_from_slice(&4022u64.to_le_bytes());
            region[0][84..88].copy_from_slice(&length.to_le_bytes());
            region[0][92..96].copy_from_slice(&3966u32.to_le_bytes());
            for word in region[11].as_chunks_mut::<4>().0 {
                word.copy_from_slice(&checksum.to_le_bytes());
            }
            region
        };
        // Independent boot checksums. The two offsets have the same checksum.
        let main = copy(2048, 32, 0x22a4_8528);
        let shorter = copy(2048, 31, 0x21a4_8528);
        let moved = copy(1 << 32, 32, 0x22a4_8528);
        let mut stale = main;
        stale[0][106] = 2;
        stale[0][112] = 20;
        let errors = [Mode::Read, Mode::Recover].map(|mode| {
            let check = |first: &[[u8; 512]; 12], second: &[[u8; 512]; 12]| {
                checked_volume(
                    2048,
                    4096,
                    &mut [0; 512],
                    &mut |lba, out| {
                        let i = (lba - 2048) as usize;
                        out.copy_from_slice(&[first, second][i / 12][i % 12]);
                        Ok(())
                    },
                    mode,
                )
            };
            assert!(check(&main, &stale).is_ok());
            assert!(check(&shorter, &shorter).is_ok());
            [check(&main, &shorter).err(), check(&main, &moved).err()]
        });
        assert_eq!(errors, [[Some(Error::InvalidBoot); 2]; 2]);
    }

    #[test]
    fn strict_mount_and_explicit_backup_recovery_are_distinct() {
        let region = boot_region();
        for fault in [0, 2, 14] {
            for mode in [Mode::Read, Mode::Write, Mode::Recover] {
                let result = locate(
                    4096,
                    &mut [0; 512],
                    &mut |lba, out| {
                        out.copy_from_slice(&region[(lba % 12) as usize]);
                        if lba == fault {
                            out[if fault == 0 { 3 } else { 28 }] ^= 1;
                        }
                        Ok(())
                    },
                    mode,
                );
                assert_eq!(result.is_ok(), mode == Mode::Recover, "{mode:?} {fault}");
            }
        }
    }

    #[test]
    fn protective_gpt_validates_both_crcs_before_reading_any_partition() {
        assert_eq!(!crc32(!0, b"123456789"), 0xcbf4_3926);
        let region = boot_region();
        let mut mbr = [0; 512];
        mbr[450] = 0xee;
        mbr[510..].copy_from_slice(&[0x55, 0xaa]);
        let mut table = [0; 512];
        table[..16].copy_from_slice(&BASIC_DATA);
        table[32..40].copy_from_slice(&128u64.to_le_bytes());
        table[40..48].copy_from_slice(&4223u64.to_le_bytes());
        let mut header = [0; 512];
        header[..8].copy_from_slice(b"EFI PART");
        for (off, value) in [
            (8, 0x10000u32),
            (12, 92),
            (80, 4),
            (84, 128),
            (88, !crc32(!0, &table)),
        ] {
            header[off..off + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (off, value) in [(24, 1u64), (32, 8191), (40, 34), (48, 8158), (72, 2)] {
            header[off..off + 8].copy_from_slice(&value.to_le_bytes());
        }
        let crc = !crc32(!0, &header[..92]);
        header[16..20].copy_from_slice(&crc.to_le_bytes());
        for (mode, fault, expected) in [
            (Mode::Read, None, Ok(128)),
            (Mode::Write, None, Err(Error::ReadOnly)),
            (Mode::Read, Some(1), Err(Error::InvalidBoot)),
            (Mode::Read, Some(2), Err(Error::InvalidBoot)),
        ] {
            let result = locate(
                8192,
                &mut [0; 512],
                &mut |lba, out| {
                    out.copy_from_slice(match lba {
                        0 => &mbr,
                        1 => &header,
                        2 => &table,
                        128..152 if fault.is_none() => &region[((lba - 128) % 12) as usize],
                        _ => panic!("unexpected device read at {lba}"),
                    });
                    if fault == Some(lba) {
                        out[20] ^= 1;
                    }
                    Ok(())
                },
                mode,
            );
            assert_eq!(result.map(|x| x.0), expected);
        }
    }

    #[test]
    fn test_locate_sector_zero() {
        let region = boot_region();
        let (base, geometry) = locate(
            4096,
            &mut [0; 512],
            &mut |lba, out| {
                out.copy_from_slice(&region[(lba % 12) as usize]);
                Ok::<(), Error>(())
            },
            Mode::Read,
        )
        .unwrap();
        assert_eq!(base, 0);
        assert_eq!(geometry.volume_sectors, 4096);
    }
}
