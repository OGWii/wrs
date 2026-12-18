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
    decode_record(input, false)
}

/// Decode one packed six-byte status header in the B/C extended RX mode.
/// Require untagged frames without checksum offload. Do not select by PID.
/// See docs/research/usb-termination.md for the reference layout.
pub fn decode_extended(input: &[u8]) -> Record<'_> {
    decode_record(input, true)
}

fn decode_record(input: &[u8], extended: bool) -> Record<'_> {
    let (offset, alignment) = if extended { (6, 4) } else { (4, 2) };
    let Some((header, _)) = input.split_first_chunk::<4>() else {
        return Record::Incomplete;
    };
    let word = u32::from_le_bytes(*header);
    let len = (word & 0x7ff) as usize;
    if !(14..=1514).contains(&len) || ((!word >> 16) & 0x7ff) as usize != len {
        return Record::Invalid;
    }
    // The length check above bounds the sum to 1520 bytes.
    let end = offset + len;
    let consumed = end.next_multiple_of(alignment);
    if input.len() < consumed {
        return Record::Incomplete;
    }
    // Reject CRC, MII, runt, stripped VLAN and checksum error flags.
    if extended && (word & 0x7000 != 0 || input[4] & 8 != 0 || input[5] & 3 != 0) {
        return Record::Invalid;
    }
    Record::Frame {
        bytes: &input[offset..end],
        consumed,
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

/// Vendor device IN requests (0xc0). MII access requires an exclusive session.
/// These numbers do not authorize a mode change or a device write.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadRequest {
    Mii = 0x07,
    Status = 0x09,
    Eeprom = 0x0b,
    ReceiveControl = 0x0f,
    NodeId = 0x13,
    PhyId = 0x19,
    Medium = 0x1a,
}

/// Status codes alone cannot identify the C revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChipCode {
    Original,
    A,
    BFamily,
}

pub fn chip_code(status: &[u8]) -> Option<ChipCode> {
    let [byte] = status else { return None };
    match byte & 0x70 {
        0 => Some(ChipCode::Original),
        0x10 => Some(ChipCode::A),
        0x20 => Some(ChipCode::BFamily),
        _ => None,
    }
}

/// Validate a node ID or three consecutive EEPROM words in wire order.
pub fn node_id(reply: &[u8]) -> Option<[u8; 6]> {
    let mac: [u8; 6] = reply.try_into().ok()?;
    (mac[0] & 1 == 0 && mac != [0; 6]).then_some(mac)
}

/// Decode a complete MII reply on either host byte order.
pub fn mii_word(reply: &[u8]) -> Option<u16> {
    Some(u16::from_le_bytes(reply.try_into().ok()?))
}

#[test]
fn control_reply_boundaries() {
    assert_eq!(chip_code(&[0x80]), Some(ChipCode::Original));
    assert_eq!(chip_code(&[0x1f]), Some(ChipCode::A));
    assert_eq!(chip_code(&[0xa1]), Some(ChipCode::BFamily));
    for bytes in [&[][..], &[0x30], &[0, 0]] {
        assert_eq!(chip_code(bytes), None);
    }
    for bytes in [&[0; 6][..], &[255; 6], &[1; 6], &[2; 5], &[2; 7]] {
        assert_eq!(node_id(bytes), None);
    }
    assert_eq!(node_id(&[2, 1, 2, 3, 4, 5]), Some([2, 1, 2, 3, 4, 5]));
    assert_eq!(mii_word(&[0x12, 0x34]), Some(0x3412));
    assert_eq!(mii_word(&[1]), None);
    assert_eq!(mii_word(&[1, 2, 3]), None);
}

#[test]
fn extended_lengths_and_flags() {
    let mut data = [0u8; 1540];
    for len in 0..=2047u16 {
        data[..2].copy_from_slice(&len.to_le_bytes());
        data[2..4].copy_from_slice(&(!len).to_le_bytes());
        if !(14..=1514).contains(&len) {
            assert!(matches!(decode_extended(&data), Record::Invalid));
            continue;
        }
        let n = usize::from(len);
        let total = (n + 9) & !3;
        assert!(matches!(
            decode_extended(&data[..total - 1]),
            Record::Incomplete
        ));
        let Record::Frame { bytes, consumed } = decode_extended(&data) else {
            panic!()
        };
        assert_eq!((bytes.len(), consumed), (n, total));
        assert!(core::ptr::eq(bytes, &data[6..6 + n]));
    }
    data[..6].copy_from_slice(&[15, 128, 240, 7, 0, 0]);
    data[24..30].copy_from_slice(&[14, 0, 241, 7, 0, 0]);
    for split in 0..24 {
        assert!(matches!(
            decode_extended(&data[..split]),
            Record::Incomplete
        ));
    }
    let Record::Frame { consumed, .. } = decode_extended(&data) else {
        panic!()
    };
    assert!(matches!(
        decode_extended(&data[consumed..44]),
        Record::Frame { consumed: 20, .. }
    ));
    for (i, bit) in [(1, 16), (1, 32), (1, 64), (2, 1), (4, 8), (5, 1), (5, 2)] {
        data[i] ^= bit;
        assert!(matches!(decode_extended(&data), Record::Invalid));
        data[i] ^= bit;
    }
}
