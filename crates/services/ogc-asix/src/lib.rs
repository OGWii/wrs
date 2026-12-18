#![no_std]

//! Portable ASIX discovery. A match does not authorize device writes.

pub fn is_candidate(vid: u16, pid: u16) -> bool {
    matches!(
        (vid, pid),
        (0x0b95, 0x7720 | 0x772a | 0x772b | 0x7e2b)
            | (0x0421, 0x772a)
            | (0x0db0, 0xa877)
            | (0x13b1, 0x0018)
            | (0x05ac, 0x1402)
            | (0x17ef, 0x7203)
    )
}

#[test]
fn match_complete_pairs() {
    assert!(is_candidate(0x05ac, 0x1402));
    assert!(is_candidate(0x0b95, 0x772b));
    assert!(!is_candidate(0x05ac, 0x772b));
    assert!(!is_candidate(0x0b95, 0x1790));
}

/// Classic ASIX framing only. Leave incomplete bytes with the caller.
pub enum Record<'a> {
    Incomplete,
    Invalid,
    Frame { bytes: &'a [u8], consumed: usize },
}

pub fn decode_classic(input: &[u8]) -> Record<'_> {
    let Some((header, body)) = input.split_first_chunk::<4>() else {
        return Record::Incomplete;
    };
    let word = u32::from_le_bytes(*header);
    let len = (word & 0x7ff) as usize;
    if !(14..=1514).contains(&len) || ((!word >> 16) & 0x7ff) as usize != len {
        return Record::Invalid;
    }
    let padded = len.next_multiple_of(2);
    if body.len() < padded {
        return Record::Incomplete;
    }
    Record::Frame {
        bytes: &body[..len],
        consumed: 4 + padded,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum EncodeError {
    InvalidFrame,
    InvalidPacketSize,
    NoSpace,
}

/// Write a single classic TX record. Do not change output on failure.
pub fn encode_classic(frame: &[u8], packet: u16, out: &mut [u8]) -> Result<usize, EncodeError> {
    if !(14..=1514).contains(&frame.len()) {
        return Err(EncodeError::InvalidFrame);
    }
    if !matches!(packet, 8 | 16 | 32 | 64 | 512) {
        return Err(EncodeError::InvalidPacketSize);
    }
    let len = frame.len() as u16;
    let end = 4 + frame.len();
    let pad = end.is_multiple_of(packet as usize);
    let total = end + 4 * usize::from(pad);
    if out.len() < total {
        return Err(EncodeError::NoSpace);
    }
    out[..2].copy_from_slice(&len.to_le_bytes());
    out[2..4].copy_from_slice(&(!len).to_le_bytes());
    out[4..end].copy_from_slice(frame);
    if pad {
        out[end..total].copy_from_slice(&[0, 0, 255, 255]);
    }
    Ok(total)
}

#[test]
fn split_odd_padding_and_aggregation() {
    let mut data = [0; 38];
    data[..4].copy_from_slice(&[15, 0, 240, 255]);
    data[20..24].copy_from_slice(&[14, 0, 241, 255]);
    for n in 0..20 {
        assert!(matches!(decode_classic(&data[..n]), Record::Incomplete));
    }
    let Record::Frame { bytes, consumed } = decode_classic(&data) else {
        panic!()
    };
    assert_eq!((bytes.len(), consumed), (15, 20));
    assert!(matches!(
        decode_classic(&data[consumed..]),
        Record::Frame { consumed: 18, .. }
    ));
    data[2] ^= 1;
    assert!(matches!(decode_classic(&data), Record::Invalid));
    assert!(matches!(decode_classic(&[0, 0, 255, 255]), Record::Invalid));
}

#[test]
fn tx_boundaries_and_capacity() {
    let mut out = [0xa5; 516];
    assert_eq!(
        encode_classic(&[1; 60], 64, &mut out[..67]),
        Err(EncodeError::NoSpace)
    );
    assert_eq!(
        encode_classic(&[1; 60], 0, &mut out),
        Err(EncodeError::InvalidPacketSize)
    );
    assert_eq!(
        encode_classic(&[1; 1515], 512, &mut out),
        Err(EncodeError::InvalidFrame)
    );
    assert_eq!(out, [0xa5; 516]);
    assert_eq!(encode_classic(&[1; 60], 64, &mut out), Ok(68));
    assert_eq!(&out[..4], &[60, 0, 195, 255]);
    assert_eq!(&out[64..68], &[0, 0, 255, 255]);
    assert_eq!(encode_classic(&[2; 508], 512, &mut out), Ok(516));
    assert_eq!(&out[512..], &[0, 0, 255, 255]);
}
