use core::ffi::CStr;

use crate::AF_INET;

pub const INET_ADDRSTRLEN: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InetConversionError {
    AddressFamily,
    BufferTooSmall,
}

/// The owned Rust equivalent of C's shared `inet_ntoa` buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ipv4Text {
    bytes: [u8; INET_ADDRSTRLEN],
    len: usize,
}

impl Ipv4Text {
    pub fn as_c_str(&self) -> &CStr {
        CStr::from_bytes_with_nul(&self.bytes[..self.len]).expect("IPv4 formatter writes one NUL")
    }
}

/// Parse historical IPv4 notation (one to four decimal, octal or hex parts).
///
/// Failure is distinct from a valid all-ones address. Unlike the legacy
/// implementation, arithmetic overflow and empty hexadecimal parts fail.
pub fn inet_aton(text: &CStr) -> Option<[u8; 4]> {
    parse(text.to_bytes(), false)
}

/// Parse four decimal octets in network byte order, with no trailing data.
pub fn inet_pton(family: u32, text: &CStr) -> Result<Option<[u8; 4]>, InetConversionError> {
    if family != AF_INET {
        return Err(InetConversionError::AddressFamily);
    }
    Ok(parse(text.to_bytes(), true))
}

fn parse(text: &[u8], decimal: bool) -> Option<[u8; 4]> {
    let mut parts = text.split(|&c| c == b'.').peekable();
    let mut octets = [0; 4];
    let mut used = 0;
    while let Some(part) = parts.next() {
        let remaining = 4usize.checked_sub(used)?;
        if remaining == 0 {
            return None;
        }
        let value = parse_part(part, decimal)?;
        if parts.peek().is_some() {
            octets[used] = u8::try_from(value).ok()?;
            used += 1;
            continue;
        }
        if decimal && remaining != 1 {
            return None;
        }
        if remaining < 4 && value >> (8 * remaining) != 0 {
            return None;
        }
        octets[used..].copy_from_slice(&value.to_be_bytes()[used..]);
        return Some(octets);
    }
    None
}

fn parse_part(part: &[u8], decimal: bool) -> Option<u32> {
    let (base, digits) = match part {
        [b'0', b'x' | b'X', digits @ ..] if !decimal => (16, digits),
        [b'0', ..] if !decimal => (8, part),
        _ => (10, part),
    };
    if digits.is_empty() {
        return None;
    }
    digits.iter().try_fold(0u32, |value, &ch| {
        let digit = match ch {
            b'0'..=b'9' => ch - b'0',
            b'a'..=b'f' => ch - b'a' + 10,
            b'A'..=b'F' => ch - b'A' + 10,
            _ => return None,
        } as u32;
        if digit >= base {
            return None;
        }
        value.checked_mul(base)?.checked_add(digit)
    })
}

/// Format IPv4 as NUL-terminated dotted decimal in caller-owned storage.
///
/// Like C, require a full `INET_ADDRSTRLEN` buffer. Leave it unchanged on
/// failure. Errors use the Rust result rather than mutating C `errno`.
pub fn inet_ntop(
    family: u32,
    address: [u8; 4],
    output: &mut [u8],
) -> Result<&CStr, InetConversionError> {
    if family != AF_INET {
        return Err(InetConversionError::AddressFamily);
    }
    if output.len() < INET_ADDRSTRLEN {
        return Err(InetConversionError::BufferTooSmall);
    }
    let text = inet_ntoa(address);
    output[..text.len].copy_from_slice(&text.bytes[..text.len]);
    Ok(CStr::from_bytes_with_nul(&output[..text.len]).expect("copied IPv4 formatter output"))
}

/// Format IPv4 into an owned value, without aliasing a shared static buffer.
pub fn inet_ntoa(address: [u8; 4]) -> Ipv4Text {
    let mut bytes = [0; INET_ADDRSTRLEN];
    let mut len = 0;
    for (index, value) in address.into_iter().enumerate() {
        if index != 0 {
            bytes[len] = b'.';
            len += 1;
        }
        if value >= 100 {
            bytes[len] = b'0' + value / 100;
            len += 1;
        }
        if value >= 10 {
            bytes[len] = b'0' + value / 10 % 10;
            len += 1;
        }
        bytes[len] = b'0' + value % 10;
        len += 1;
    }
    Ipv4Text {
        bytes,
        len: len + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_notation_and_broadcast() {
        assert_eq!(inet_aton(c"255.255.255.255"), Some([255; 4]));
        assert_eq!(inet_aton(c"0xffffffff"), Some([255; 4]));
        assert_eq!(inet_aton(c"012.0xa.000010.9"), Some([10, 10, 8, 9]));
        assert_eq!(inet_aton(c"1.0xffffff"), Some([1, 255, 255, 255]));
        assert_eq!(inet_aton(c"1.2.0xabcd"), Some([1, 2, 0xab, 0xcd]));
        for invalid in [
            c"",
            c".1",
            c"1.",
            c"0x",
            c"1.2.3.4.5",
            c"1.2.3.4 ",
            c"4294967296",
        ] {
            assert_eq!(inet_aton(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn strict_decimal_and_family() {
        assert_eq!(
            inet_pton(AF_INET, c"001.002.003.004"),
            Ok(Some([1, 2, 3, 4]))
        );
        for invalid in [
            c"1.2.3",
            c"1.2.3.256",
            c"1.2.0x3.4",
            c"+1.2.3.4",
            c"1.2.3.4\t",
        ] {
            assert_eq!(inet_pton(AF_INET, invalid), Ok(None), "{invalid:?}");
        }
        assert_eq!(
            inet_pton(999, c"1.2.3.4"),
            Err(InetConversionError::AddressFamily)
        );
    }

    #[test]
    fn all_byte_values_round_trip() {
        for value in 0..=255 {
            for address in [[value, 0, 9, 100], [255, 1, 88, value]] {
                let text = inet_ntoa(address);
                assert_eq!(inet_pton(AF_INET, text.as_c_str()), Ok(Some(address)));
            }
        }
    }

    #[test]
    fn bounded_write_and_independent_values() {
        let a = inet_ntoa([123, 135, 245, 239]);
        let b = inet_ntoa([1, 0, 9, 100]);
        assert_eq!(a.as_c_str(), c"123.135.245.239");
        assert_eq!(b.as_c_str(), c"1.0.9.100");
        let mut dst = [0xa5; 17];
        assert_eq!(
            inet_ntop(AF_INET, [255; 4], &mut dst),
            Ok(c"255.255.255.255")
        );
        assert_eq!(dst[16], 0xa5);
        let mut short = [0xa5; 15];
        assert_eq!(
            inet_ntop(AF_INET, [1; 4], &mut short),
            Err(InetConversionError::BufferTooSmall)
        );
        assert_eq!(short, [0xa5; 15]);
        assert_eq!(
            inet_ntop(999, [1; 4], &mut dst),
            Err(InetConversionError::AddressFamily)
        );
    }
}
