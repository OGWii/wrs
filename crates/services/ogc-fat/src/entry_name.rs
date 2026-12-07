//! FAT long names and short aliases shared by enumeration and lookup.

extern crate alloc;
use alloc::vec::Vec;

#[derive(Copy, Clone)]
pub(super) struct LfnEntry {
    ordinal: u8,
    checksum: u8,
    format_valid: bool,
    chars: [u16; 13],
}

fn lfn_chars<'a>(
    entry: &[u8],
    stack: &'a [LfnEntry],
) -> Option<impl Iterator<Item = u16> + Clone + 'a> {
    valid_lfn_stack(entry, stack).then(|| {
        stack
            .iter()
            .rev()
            .flat_map(|part| part.chars)
            .take_while(|&ch| ch != 0 && ch != 0xffff)
    })
}

pub(super) fn entry_name_matches(entry: &[u8], stack: &[LfnEntry], target: &[u8]) -> bool {
    let (base, ext) = short_name_parts(&entry[..11]);
    // The old fallback spelling and the short alias differ only in ASCII case.
    // Compare the borrowed fields without making a String for each miss.
    let short_matches = if ext.is_empty() {
        base.eq_ignore_ascii_case(target)
    } else {
        target.len() == base.len() + 1 + ext.len()
            && target[base.len()] == b'.'
            && base.eq_ignore_ascii_case(&target[..base.len()])
            && ext.eq_ignore_ascii_case(&target[base.len() + 1..])
    };
    short_matches
        || lfn_chars(entry, stack).is_some_and(|chars| {
            chars
                .map(|ch| (ch <= 0x7f).then(|| (ch as u8).to_ascii_lowercase()))
                .eq(target.iter().map(|b| Some(b.to_ascii_lowercase())))
        })
}

pub(super) fn decode_entry_name(entry: &[u8], lfn_stack: &[LfnEntry]) -> (Vec<u8>, bool) {
    if let Some(chars) = lfn_chars(entry, lfn_stack)
        && chars.clone().all(|ch| ch <= 0x7f)
    {
        return (chars.map(|ch| ch as u8).collect(), true);
    }
    (short_name_bytes(&entry[..11]), false)
}

fn valid_lfn_stack(short_entry: &[u8], lfn_stack: &[LfnEntry]) -> bool {
    let Some(first) = lfn_stack.first() else {
        return false;
    };
    let count = lfn_stack.len();
    if count > 20 || first.ordinal & 0x40 == 0 || usize::from(first.ordinal & 0x1f) != count {
        return false;
    }
    let checksum = short_name_checksum(short_entry[..11].try_into().unwrap());
    lfn_stack.iter().enumerate().all(|(index, part)| {
        let expected = (count - index) as u8;
        part.ordinal & 0x1f == expected
            && part.ordinal & 0x40 == if index == 0 { 0x40 } else { 0 }
            && part.ordinal & 0xa0 == 0
            && part.checksum == checksum
            && part.format_valid
    })
}

pub(super) fn parse_lfn_entry(entry: &[u8]) -> LfnEntry {
    let mut chars = [0u16; 13];
    let positions = [(1, 5), (14, 6), (28, 2)];
    let mut idx = 0;
    for (start, count) in positions {
        for n in 0..count {
            let pos = start + n * 2;
            chars[idx] = u16::from_le_bytes([entry[pos], entry[pos + 1]]);
            idx += 1;
        }
    }
    LfnEntry {
        ordinal: entry[0],
        checksum: entry[13],
        format_valid: entry[12] == 0 && entry[26] == 0 && entry[27] == 0,
        chars,
    }
}

pub(super) fn short_name_checksum(short_name: &[u8; 11]) -> u8 {
    let mut sum = 0u8;
    for &byte in short_name {
        sum = ((sum & 1) << 7).wrapping_add(sum >> 1).wrapping_add(byte);
    }
    sum
}

pub(super) fn short_name_parts(short_name: &[u8]) -> (&[u8], &[u8]) {
    let base_end = short_name[..8]
        .iter()
        .rposition(|&b| b != b' ')
        .map_or(0, |i| i + 1);
    let ext_end = short_name[8..11]
        .iter()
        .rposition(|&b| b != b' ')
        .map_or(0, |i| i + 1);
    (&short_name[..base_end], &short_name[8..8 + ext_end])
}

fn short_name_bytes(short_name: &[u8]) -> Vec<u8> {
    let (base, ext) = short_name_parts(short_name);
    let mut out = Vec::new();
    out.extend(base.iter().map(u8::to_ascii_lowercase));
    if !ext.is_empty() {
        out.push(b'.');
        out.extend(ext.iter().map(u8::to_ascii_lowercase));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_matches_short_alias_or_valid_ascii_long_name() {
        let mut entry = [0u8; 32];
        entry[..11].copy_from_slice(b"ALBUM~1 DOL");
        // FAT short-name checksum for the exact 11 bytes above.
        const CHECKSUM: u8 = 156;
        assert_eq!(short_name_checksum(b"ALBUM~1 DOL"), CHECKSUM);
        let mut stack = [
            LfnEntry {
                ordinal: 0x42,
                checksum: CHECKSUM,
                format_valid: true,
                chars: [
                    114, 46, 100, 111, 108, 0, 65535, 65535, 65535, 65535, 65535, 65535, 65535,
                ],
            },
            LfnEntry {
                ordinal: 1,
                checksum: CHECKSUM,
                format_valid: true,
                chars: [65, 108, 98, 117, 109, 32, 76, 97, 117, 110, 99, 104, 101],
            },
        ];
        assert_eq!(decode_entry_name(&entry, &stack).0, b"Album Launcher.dol");
        assert!(entry_name_matches(&entry, &stack, b"album launcher.DOL"));
        assert!(entry_name_matches(&entry, &stack, b"ALBUM~1.dol"));
        assert!(!entry_name_matches(&entry, &stack, b"Album Launcher"));
        assert!(!entry_name_matches(&entry, &stack, b"ALBUM~1dol"));
        stack[0].checksum ^= 1;
        assert!(!entry_name_matches(&entry, &stack, b"Album Launcher.dol"));
        assert!(entry_name_matches(&entry, &stack, b"album~1.dol"));

        stack[0].checksum = CHECKSUM;
        stack[1].chars[0] = 0x0141; // must not truncate to ASCII 'A'
        assert!(!entry_name_matches(&entry, &stack, b"Album Launcher.dol"));
        assert!(entry_name_matches(&entry, &stack, b"album~1.dol"));
    }
}
