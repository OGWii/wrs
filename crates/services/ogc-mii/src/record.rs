//! Mii record structures, bit-field packing/unpacking, validation, name encoding,
//! creation IDs, and `.mii` / `RFLStoreData` import/export.

use alloc::string::String;

use crate::error::{MiiError, MiiResult};

pub const MII_SIZE: usize = 74;
pub const MII_STORE_SIZE: usize = 76;
pub const MII_NAME_MAX: usize = 10;
pub const MII_NAME_UTF8_MAX: usize = 31;
pub const MII_ID_SIZE: usize = 8;

pub const MII_MALE: u8 = 0;
pub const MII_FEMALE: u8 = 1;
pub const MII_ANY: i32 = -1;

pub const MII_CHILD: i32 = 0;
pub const MII_ADULT: i32 = 1;
pub const MII_ELDER: i32 = 2;

pub const MII_ID_NORMAL: u32 = 0x8000_0000;
pub const MII_ID_DS: u32 = 0x4000_0000;
pub const MII_ID_TEMP: u32 = 0x2000_0000;

pub const MII_RED: u8 = 0;
pub const MII_ORANGE: u8 = 1;
pub const MII_YELLOW: u8 = 2;
pub const MII_LIGHT_GREEN: u8 = 3;
pub const MII_GREEN: u8 = 4;
pub const MII_BLUE: u8 = 5;
pub const MII_LIGHT_BLUE: u8 = 6;
pub const MII_PINK: u8 = 7;
pub const MII_PURPLE: u8 = 8;
pub const MII_BROWN: u8 = 9;
pub const MII_WHITE: u8 = 10;
pub const MII_BLACK: u8 = 11;

const TICKS_2006: u64 = 11_505_369_649_262_175;
const TICKS_PER_SEC: u64 = 60_750_000;

/// Favourite colours as numbered by Nintendo RVLFaceLib (`RFLFavoriteColor`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum FavColor {
    Red = MII_RED,
    Orange = MII_ORANGE,
    Yellow = MII_YELLOW,
    LightGreen = MII_LIGHT_GREEN,
    Green = MII_GREEN,
    Blue = MII_BLUE,
    LightBlue = MII_LIGHT_BLUE,
    Pink = MII_PINK,
    Purple = MII_PURPLE,
    Brown = MII_BROWN,
    White = MII_WHITE,
    Black = MII_BLACK,
}

impl FavColor {
    /// Converts a raw numeric colour index (`0..=11`) into `FavColor`.
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            MII_RED => Some(Self::Red),
            MII_ORANGE => Some(Self::Orange),
            MII_YELLOW => Some(Self::Yellow),
            MII_LIGHT_GREEN => Some(Self::LightGreen),
            MII_GREEN => Some(Self::Green),
            MII_BLUE => Some(Self::Blue),
            MII_LIGHT_BLUE => Some(Self::LightBlue),
            MII_PINK => Some(Self::Pink),
            MII_PURPLE => Some(Self::Purple),
            MII_BROWN => Some(Self::Brown),
            MII_WHITE => Some(Self::White),
            MII_BLACK => Some(Self::Black),
            _ => None,
        }
    }

    /// Returns the lowercase English name used by `mii_color_name()`.
    pub const fn as_str(self) -> &'static str {
        mii_color_name(self as i32)
    }
}

/// 74-byte `RFLCharData` raw record.
pub type RawMii = [u8; MII_SIZE];
/// 76-byte `RFLStoreData` record (74 bytes + big-endian CRC-16/XMODEM).
pub type StoreMii = [u8; MII_STORE_SIZE];
/// 8-byte creation ID.
pub type MiiCreationId = [u8; MII_ID_SIZE];

/// Unpacked Mii character fields matching `mii` in `sdk/mii/mii.h`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Mii {
    pub sex: u8,
    pub birth_month: u8,
    pub birth_day: u8,
    pub fav_color: u8,
    pub favorite: u8,
    pub name: [u16; MII_NAME_MAX],
    pub height: u8,
    pub build: u8,
    pub id: MiiCreationId,
    pub face_type: u8,
    pub face_color: u8,
    pub face_tex: u8,
    pub local_only: u8,
    pub kind: u8,
    pub hair_type: u8,
    pub hair_color: u8,
    pub hair_flip: u8,
    pub brow_type: u8,
    pub brow_rotate: u8,
    pub brow_color: u8,
    pub brow_scale: u8,
    pub brow_y: u8,
    pub brow_x: u8,
    pub eye_type: u8,
    pub eye_rotate: u8,
    pub eye_y: u8,
    pub eye_color: u8,
    pub eye_scale: u8,
    pub eye_x: u8,
    pub nose_type: u8,
    pub nose_scale: u8,
    pub nose_y: u8,
    pub mouth_type: u8,
    pub mouth_color: u8,
    pub mouth_scale: u8,
    pub mouth_y: u8,
    pub glass_type: u8,
    pub glass_color: u8,
    pub glass_scale: u8,
    pub glass_y: u8,
    pub mustache: u8,
    pub beard_type: u8,
    pub beard_color: u8,
    pub beard_scale: u8,
    pub beard_y: u8,
    pub mole: u8,
    pub mole_scale: u8,
    pub mole_y: u8,
    pub mole_x: u8,
    pub creator: [u16; MII_NAME_MAX],
    pub reserved: [u8; 7],
}

#[inline]
pub(crate) fn get_be16(buf: &[u8], offset: usize) -> u16 {
    u16::from_be_bytes([buf[offset], buf[offset + 1]])
}

#[inline]
pub(crate) fn put_be16(buf: &mut [u8], offset: usize, value: u16) {
    let bytes = value.to_be_bytes();
    buf[offset] = bytes[0];
    buf[offset + 1] = bytes[1];
}

#[inline]
pub(crate) fn get_be32(buf: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

#[inline]
pub(crate) fn put_be32(buf: &mut [u8], offset: usize, value: u32) {
    let bytes = value.to_be_bytes();
    buf[offset..offset + 4].copy_from_slice(&bytes);
}

/// Computes CRC-16/XMODEM (polynomial `0x1021`, initial value `0`).
pub fn mii_crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if (crc & 0x8000) != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Returns the English colour name for `fav_color` (`0..=11`), or `"?"` if out of range.
pub const fn mii_color_name(fav_color: i32) -> &'static str {
    match fav_color {
        0 => "red",
        1 => "orange",
        2 => "yellow",
        3 => "light green",
        4 => "green",
        5 => "blue",
        6 => "light blue",
        7 => "pink",
        8 => "purple",
        9 => "brown",
        10 => "white",
        11 => "black",
        _ => "?",
    }
}

#[inline]
const fn extract_bits(word: u16, shift: u8, bits: u8) -> u8 {
    ((word >> shift) & ((1u16 << bits) - 1)) as u8
}

#[inline]
const fn insert_bits(val: u8, shift: u8, bits: u8) -> u16 {
    ((val as u16) & ((1u16 << bits) - 1)) << shift
}

/// Unpacks a 74-byte `RFLCharData` record into a `Mii` struct without validation.
pub fn mii_unpack(raw: &RawMii) -> Mii {
    let mut m = Mii::default();

    let w00 = get_be16(raw, 0x00);
    m.reserved[0] = extract_bits(w00, 15, 1);
    m.sex = extract_bits(w00, 14, 1);
    m.birth_month = extract_bits(w00, 10, 4);
    m.birth_day = extract_bits(w00, 5, 5);
    m.fav_color = extract_bits(w00, 1, 4);
    m.favorite = extract_bits(w00, 0, 1);

    for i in 0..MII_NAME_MAX {
        m.name[i] = get_be16(raw, 0x02 + 2 * i);
        m.creator[i] = get_be16(raw, 0x36 + 2 * i);
    }
    m.height = raw[0x16];
    m.build = raw[0x17];
    m.id.copy_from_slice(&raw[0x18..0x20]);

    let w20 = get_be16(raw, 0x20);
    m.face_type = extract_bits(w20, 13, 3);
    m.face_color = extract_bits(w20, 10, 3);
    m.face_tex = extract_bits(w20, 6, 4);
    m.reserved[1] = extract_bits(w20, 3, 3);
    m.local_only = extract_bits(w20, 2, 1);
    m.kind = extract_bits(w20, 0, 2);

    let w22 = get_be16(raw, 0x22);
    m.hair_type = extract_bits(w22, 9, 7);
    m.hair_color = extract_bits(w22, 6, 3);
    m.hair_flip = extract_bits(w22, 5, 1);
    m.reserved[2] = extract_bits(w22, 0, 5);

    let w24 = get_be16(raw, 0x24);
    m.brow_type = extract_bits(w24, 11, 5);
    m.brow_rotate = extract_bits(w24, 6, 5);
    m.reserved[3] = extract_bits(w24, 0, 6);

    let w26 = get_be16(raw, 0x26);
    m.brow_color = extract_bits(w26, 13, 3);
    m.brow_scale = extract_bits(w26, 9, 4);
    m.brow_y = extract_bits(w26, 4, 5);
    m.brow_x = extract_bits(w26, 0, 4);

    let w28 = get_be16(raw, 0x28);
    m.eye_type = extract_bits(w28, 10, 6);
    m.eye_rotate = extract_bits(w28, 5, 5);
    m.eye_y = extract_bits(w28, 0, 5);

    let w2a = get_be16(raw, 0x2A);
    m.eye_color = extract_bits(w2a, 13, 3);
    m.eye_scale = extract_bits(w2a, 9, 4);
    m.eye_x = extract_bits(w2a, 5, 4);
    m.reserved[4] = extract_bits(w2a, 0, 5);

    let w2c = get_be16(raw, 0x2C);
    m.nose_type = extract_bits(w2c, 12, 4);
    m.nose_scale = extract_bits(w2c, 8, 4);
    m.nose_y = extract_bits(w2c, 3, 5);
    m.reserved[5] = extract_bits(w2c, 0, 3);

    let w2e = get_be16(raw, 0x2E);
    m.mouth_type = extract_bits(w2e, 11, 5);
    m.mouth_color = extract_bits(w2e, 9, 2);
    m.mouth_scale = extract_bits(w2e, 5, 4);
    m.mouth_y = extract_bits(w2e, 0, 5);

    let w30 = get_be16(raw, 0x30);
    m.glass_type = extract_bits(w30, 12, 4);
    m.glass_color = extract_bits(w30, 9, 3);
    m.glass_scale = extract_bits(w30, 5, 4);
    m.glass_y = extract_bits(w30, 0, 5);

    let w32 = get_be16(raw, 0x32);
    m.mustache = extract_bits(w32, 14, 2);
    m.beard_type = extract_bits(w32, 12, 2);
    m.beard_color = extract_bits(w32, 9, 3);
    m.beard_scale = extract_bits(w32, 5, 4);
    m.beard_y = extract_bits(w32, 0, 5);

    let w34 = get_be16(raw, 0x34);
    m.mole = extract_bits(w34, 15, 1);
    m.mole_scale = extract_bits(w34, 11, 4);
    m.mole_y = extract_bits(w34, 6, 5);
    m.mole_x = extract_bits(w34, 1, 5);
    m.reserved[6] = extract_bits(w34, 0, 1);

    m
}

/// Packs a `Mii` struct into a 74-byte `RFLCharData` record, masking each field to its bit width.
pub fn mii_pack(m: &Mii) -> RawMii {
    let mut raw = [0u8; MII_SIZE];

    let w00 = insert_bits(m.reserved[0], 15, 1)
        | insert_bits(m.sex, 14, 1)
        | insert_bits(m.birth_month, 10, 4)
        | insert_bits(m.birth_day, 5, 5)
        | insert_bits(m.fav_color, 1, 4)
        | insert_bits(m.favorite, 0, 1);
    put_be16(&mut raw, 0x00, w00);

    for i in 0..MII_NAME_MAX {
        put_be16(&mut raw, 0x02 + 2 * i, m.name[i]);
        put_be16(&mut raw, 0x36 + 2 * i, m.creator[i]);
    }
    raw[0x16] = m.height;
    raw[0x17] = m.build;
    raw[0x18..0x20].copy_from_slice(&m.id);

    let w20 = insert_bits(m.face_type, 13, 3)
        | insert_bits(m.face_color, 10, 3)
        | insert_bits(m.face_tex, 6, 4)
        | insert_bits(m.reserved[1], 3, 3)
        | insert_bits(m.local_only, 2, 1)
        | insert_bits(m.kind, 0, 2);
    put_be16(&mut raw, 0x20, w20);

    let w22 = insert_bits(m.hair_type, 9, 7)
        | insert_bits(m.hair_color, 6, 3)
        | insert_bits(m.hair_flip, 5, 1)
        | insert_bits(m.reserved[2], 0, 5);
    put_be16(&mut raw, 0x22, w22);

    let w24 = insert_bits(m.brow_type, 11, 5)
        | insert_bits(m.brow_rotate, 6, 5)
        | insert_bits(m.reserved[3], 0, 6);
    put_be16(&mut raw, 0x24, w24);

    let w26 = insert_bits(m.brow_color, 13, 3)
        | insert_bits(m.brow_scale, 9, 4)
        | insert_bits(m.brow_y, 4, 5)
        | insert_bits(m.brow_x, 0, 4);
    put_be16(&mut raw, 0x26, w26);

    let w28 = insert_bits(m.eye_type, 10, 6)
        | insert_bits(m.eye_rotate, 5, 5)
        | insert_bits(m.eye_y, 0, 5);
    put_be16(&mut raw, 0x28, w28);

    let w2a = insert_bits(m.eye_color, 13, 3)
        | insert_bits(m.eye_scale, 9, 4)
        | insert_bits(m.eye_x, 5, 4)
        | insert_bits(m.reserved[4], 0, 5);
    put_be16(&mut raw, 0x2A, w2a);

    let w2c = insert_bits(m.nose_type, 12, 4)
        | insert_bits(m.nose_scale, 8, 4)
        | insert_bits(m.nose_y, 3, 5)
        | insert_bits(m.reserved[5], 0, 3);
    put_be16(&mut raw, 0x2C, w2c);

    let w2e = insert_bits(m.mouth_type, 11, 5)
        | insert_bits(m.mouth_color, 9, 2)
        | insert_bits(m.mouth_scale, 5, 4)
        | insert_bits(m.mouth_y, 0, 5);
    put_be16(&mut raw, 0x2E, w2e);

    let w30 = insert_bits(m.glass_type, 12, 4)
        | insert_bits(m.glass_color, 9, 3)
        | insert_bits(m.glass_scale, 5, 4)
        | insert_bits(m.glass_y, 0, 5);
    put_be16(&mut raw, 0x30, w30);

    let w32 = insert_bits(m.mustache, 14, 2)
        | insert_bits(m.beard_type, 12, 2)
        | insert_bits(m.beard_color, 9, 3)
        | insert_bits(m.beard_scale, 5, 4)
        | insert_bits(m.beard_y, 0, 5);
    put_be16(&mut raw, 0x32, w32);

    let w34 = insert_bits(m.mole, 15, 1)
        | insert_bits(m.mole_scale, 11, 4)
        | insert_bits(m.mole_y, 6, 5)
        | insert_bits(m.mole_x, 1, 5)
        | insert_bits(m.reserved[6], 0, 1);
    put_be16(&mut raw, 0x34, w34);

    raw
}

const fn birthday_ok(month: u8, day: u8) -> bool {
    const DAYS: [u8; 13] = [0, 31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if month == 0 || day == 0 {
        return month == 0 && day == 0;
    }
    month <= 12 && day <= DAYS[month as usize]
}

/// Validates every field of `m` against RFL's `RFLiCheckValidInfo` rules.
///
/// Returns `Ok(())` if accepted by the Wii, or `Err(reason)` naming the first failure.
pub fn mii_check(m: &Mii) -> Result<(), &'static str> {
    let checks: [(u8, u8, u8, Option<&'static str>, &'static str); 45] = [
        (m.sex, 0, 1, None, "sex above 1"),
        (m.face_type, 0, 7, None, "face type above 7"),
        (m.face_color, 0, 5, None, "face colour above 5"),
        (m.face_tex, 0, 11, None, "face features above 11"),
        (m.hair_type, 0, 71, None, "hair type above 71"),
        (m.hair_color, 0, 7, None, "hair colour above 7"),
        (m.hair_flip, 0, 1, None, "hair flip above 1"),
        (m.eye_type, 0, 47, None, "eye type above 47"),
        (m.eye_color, 0, 5, None, "eye colour above 5"),
        (m.eye_scale, 0, 7, None, "eye scale above 7"),
        (m.eye_rotate, 0, 7, None, "eye rotation above 7"),
        (m.eye_x, 0, 12, None, "eye X above 12"),
        (m.eye_y, 0, 18, None, "eye Y above 18"),
        (m.brow_type, 0, 23, None, "eyebrow type above 23"),
        (m.brow_color, 0, 7, None, "eyebrow colour above 7"),
        (m.brow_scale, 0, 8, None, "eyebrow scale above 8"),
        (m.brow_rotate, 0, 11, None, "eyebrow rotation above 11"),
        (m.brow_x, 0, 12, None, "eyebrow X above 12"),
        (
            m.brow_y,
            3,
            18,
            Some("eyebrow Y below 3"),
            "eyebrow Y above 18",
        ),
        (m.nose_type, 0, 11, None, "nose type above 11"),
        (m.nose_scale, 0, 8, None, "nose scale above 8"),
        (m.nose_y, 0, 18, None, "nose Y above 18"),
        (m.mouth_type, 0, 23, None, "mouth type above 23"),
        (m.mouth_color, 0, 2, None, "mouth colour above 2"),
        (m.mouth_scale, 0, 8, None, "mouth scale above 8"),
        (m.mouth_y, 0, 18, None, "mouth Y above 18"),
        (m.mustache, 0, 3, None, "mustache above 3"),
        (m.beard_type, 0, 3, None, "beard type above 3"),
        (m.beard_color, 0, 7, None, "beard colour above 7"),
        (m.beard_scale, 0, 8, None, "beard scale above 8"),
        (m.beard_y, 0, 16, None, "beard Y above 16"),
        (m.glass_type, 0, 8, None, "glasses type above 8"),
        (m.glass_color, 0, 5, None, "glasses colour above 5"),
        (m.glass_scale, 0, 7, None, "glasses scale above 7"),
        (m.glass_y, 0, 20, None, "glasses Y above 20"),
        (m.mole, 0, 1, None, "mole above 1"),
        (m.mole_scale, 0, 8, None, "mole scale above 8"),
        (m.mole_x, 0, 16, None, "mole X above 16"),
        (m.mole_y, 0, 30, None, "mole Y above 30"),
        (m.height, 0, 128, None, "height above 128"),
        (m.build, 0, 128, None, "build above 128"),
        (m.fav_color, 0, 11, None, "favourite colour above 11"),
        (m.favorite, 0, 1, None, "favourite above 1"),
        (m.local_only, 0, 1, None, "local only above 1"),
        (m.kind, 0, 3, None, "kind above 3"),
    ];

    for (val, min, max, low_msg, high_msg) in checks {
        if val < min {
            return Err(low_msg.unwrap_or(high_msg));
        }
        if val > max {
            return Err(high_msg);
        }
    }

    if !birthday_ok(m.birth_month, m.birth_day) {
        return Err("not a real birthday");
    }
    if m.name[0] == 0 {
        return Err("no name");
    }
    if mii_id_empty(&m.id) {
        return Err("no creation ID (mii_make_id)");
    }
    if (mii_id_flags(&m.id) & (MII_ID_NORMAL | MII_ID_TEMP)) == 0 && m.local_only == 0 {
        return Err("a special creation ID on a Mii that is not local only");
    }
    Ok(())
}

#[inline]
pub(crate) fn is_storable(m: &Mii) -> bool {
    mii_check(m).is_ok() && (mii_id_flags(&m.id) & MII_ID_TEMP) == 0
}

fn utf8_next(bytes: &[u8], idx: &mut usize) -> u32 {
    let lead = bytes[*idx];
    *idx += 1;
    if lead < 0x80 {
        return lead as u32;
    }

    let (more, min, mut code) = if (0xc2..0xe0).contains(&lead) {
        (1usize, 0x80u32, (lead & 0x1f) as u32)
    } else if (0xe0..0xf0).contains(&lead) {
        (2usize, 0x800u32, (lead & 0x0f) as u32)
    } else if (0xf0..0xf5).contains(&lead) {
        (3usize, 0x10000u32, (lead & 0x07) as u32)
    } else {
        return 0xfffd;
    };

    for _ in 0..more {
        let Some(&cont) = bytes.get(*idx) else {
            return 0xfffd;
        };
        if (cont & 0xc0) != 0x80 {
            return 0xfffd;
        }
        *idx += 1;
        code = (code << 6) | ((cont & 0x3f) as u32);
    }

    if code < min || code > 0x10_ffff || (0xd800..0xe000).contains(&code) {
        0xfffd
    } else {
        code
    }
}

/// Encodes raw UTF-8 bytes into up to 10 UTF-16 code units, stopping at NUL or slice end.
///
/// Invalid UTF-8 sequences become `U+FFFD`. Supplementary characters are only kept if
/// both surrogate units fit within `MII_NAME_MAX`.
pub fn mii_set_name_bytes(utf8: &[u8]) -> ([u16; MII_NAME_MAX], usize) {
    let mut name = [0u16; MII_NAME_MAX];
    let mut idx = 0usize;
    let mut n = 0usize;

    while let Some(&b) = utf8.get(idx) {
        if b == 0 {
            break;
        }
        let c = utf8_next(utf8, &mut idx);
        if c >= 0x10000 {
            if n + 2 > MII_NAME_MAX {
                break;
            }
            let cp = c - 0x10000;
            name[n] = (0xd800 | (cp >> 10)) as u16;
            name[n + 1] = (0xdc00 | (cp & 0x3ff)) as u16;
            n += 2;
        } else {
            if n + 1 > MII_NAME_MAX {
                break;
            }
            name[n] = c as u16;
            n += 1;
        }
    }

    (name, n)
}

/// Encodes a UTF-8 `&str` into up to 10 UTF-16 code units, returning `(units, count)`.
pub fn mii_set_name(utf8: &str) -> ([u16; MII_NAME_MAX], usize) {
    mii_set_name_bytes(utf8.as_bytes())
}

fn decode_utf16_unit(name: &[u16; MII_NAME_MAX], index: &mut usize) -> char {
    let c = name[*index] as u32;
    let cp = if (0xd800..0xdc00).contains(&c)
        && *index + 1 < MII_NAME_MAX
        && (0xdc00..0xe000).contains(&(name[*index + 1] as u32))
    {
        *index += 1;
        0x10000 + ((c - 0xd800) << 10) + (name[*index] as u32 - 0xdc00)
    } else if (0xd800..0xe000).contains(&c) {
        0xfffd
    } else {
        c
    };
    char::from_u32(cp).unwrap_or('\u{FFFD}')
}

/// Decodes a 10-unit UTF-16 name into a UTF-8 `String` truncated at whole characters
/// to at most `max_utf8_bytes` bytes.
pub fn mii_get_name(name: &[u16; MII_NAME_MAX], max_utf8_bytes: usize) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    while i < MII_NAME_MAX && name[i] != 0 {
        let ch = decode_utf16_unit(name, &mut i);
        if out.len() + ch.len_utf8() > max_utf8_bytes {
            break;
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// Decodes a 10-unit UTF-16 name into `buf` as NUL-terminated UTF-8, matching C `mii_get_name`.
///
/// Returns the byte length written excluding the trailing NUL byte.
pub fn mii_get_name_into(name: &[u16; MII_NAME_MAX], buf: &mut [u8]) -> usize {
    if buf.is_empty() {
        return 0;
    }
    let mut n = 0usize;
    let mut i = 0usize;
    let mut enc = [0u8; 4];

    while i < MII_NAME_MAX && name[i] != 0 {
        let ch = decode_utf16_unit(name, &mut i);
        let encoded = ch.encode_utf8(&mut enc).as_bytes();
        if n + encoded.len() + 1 > buf.len() {
            break;
        }
        buf[n..n + encoded.len()].copy_from_slice(encoded);
        n += encoded.len();
        i += 1;
    }
    buf[n] = 0;
    n
}

/// Builds a plain default Mii named `"Mii"` with middle height/build and no creation ID.
pub fn mii_default(sex: i32) -> Mii {
    let female = sex == MII_FEMALE as i32;
    let (name, _) = mii_set_name("Mii");
    Mii {
        sex: if female { MII_FEMALE } else { MII_MALE },
        name,
        height: 64,
        build: 64,
        hair_type: if female { 12 } else { 33 },
        hair_color: 1,
        brow_type: if female { 0 } else { 6 },
        brow_color: 1,
        brow_scale: 4,
        brow_rotate: 6,
        brow_x: 2,
        brow_y: 10,
        eye_type: if female { 4 } else { 2 },
        eye_scale: 4,
        eye_rotate: if female { 3 } else { 4 },
        eye_x: 2,
        eye_y: 12,
        nose_type: 1,
        nose_scale: if female { 3 } else { 4 },
        nose_y: 9,
        mouth_type: if female { 23 } else { 1 },
        mouth_scale: 4,
        mouth_y: 13,
        glass_scale: 4,
        glass_y: 10,
        mole_scale: 4,
        mole_x: 2,
        mole_y: 20,
        ..Mii::default()
    }
}

fn rnd(seed: &mut u32, n: u32) -> u32 {
    let mut x = if *seed != 0 { *seed } else { 0x9e37_79b9 };
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *seed = x;
    if n != 0 { x % n } else { 0 }
}

/// Generates a random Mii following Nintendo RFL's proportions (`RFLi_MakeRandomFace`).
pub fn mii_random(mut sex: i32, mut age: i32, seed: &mut u32) -> Mii {
    if sex != MII_MALE as i32 && sex != MII_FEMALE as i32 {
        sex = rnd(seed, 2) as i32;
    }
    if age != MII_CHILD && age != MII_ADULT && age != MII_ELDER {
        let r = rnd(seed, 10);
        age = if r < 4 {
            MII_CHILD
        } else if r < 8 {
            MII_ADULT
        } else {
            MII_ELDER
        };
    }

    let mut m = mii_default(sex);
    let low = (if sex == MII_FEMALE as i32 {
        rnd(seed, 3)
    } else {
        0
    } + if age == MII_CHILD { rnd(seed, 3) } else { 0 }) as u8;

    m.face_type = rnd(seed, if age == MII_CHILD { 6 } else { 8 }) as u8;
    m.face_color = rnd(seed, 6) as u8;
    m.face_tex = if age == MII_ELDER && rnd(seed, 2) != 0 {
        4 + rnd(seed, 4)
    } else if rnd(seed, 4) != 0 {
        0
    } else {
        rnd(seed, 12)
    } as u8;

    m.hair_type = rnd(seed, 72) as u8;
    m.hair_color = if age == MII_ELDER && rnd(seed, 10) < 6 {
        4
    } else {
        rnd(seed, 8)
    } as u8;
    m.hair_flip = rnd(seed, 2) as u8;

    m.eye_type = rnd(seed, 48) as u8;
    m.eye_color = rnd(seed, 6) as u8;
    m.eye_y = 12 + low;

    m.brow_type = rnd(seed, 24) as u8;
    m.brow_color = m.hair_color;
    m.brow_y = 10 + low;

    m.nose_type = rnd(seed, 12) as u8;
    m.nose_y = 9 + low;

    m.mouth_type = rnd(seed, 24) as u8;
    m.mouth_color = if sex == MII_FEMALE as i32 {
        rnd(seed, 3)
    } else {
        0
    } as u8;
    m.mouth_y = 13 + low;

    if sex == MII_MALE as i32 && age != MII_CHILD && rnd(seed, 10) < 2 {
        let r = rnd(seed, 3);
        m.mustache = if r != 0 { 1 + rnd(seed, 3) } else { 0 } as u8;
        m.beard_type = if r != 1 { 1 + rnd(seed, 3) } else { 0 } as u8;
        m.beard_color = m.hair_color;
        m.beard_scale = 4;
        m.beard_y = 10;
    }

    let r = rnd(seed, 10);
    let want_glasses = match age {
        MII_CHILD => r == 0,
        MII_ADULT => r < 3,
        _ => r < 5,
    };
    if want_glasses {
        m.glass_type = (1 + rnd(seed, 8)) as u8;
    }
    m.glass_y = 10 + low;

    m.mole_x = rnd(seed, 17) as u8;
    m.mole_y = rnd(seed, 31) as u8;
    m.fav_color = rnd(seed, 12) as u8;

    m
}

/// Returns `true` when all 8 bytes of `id` are zero.
#[inline]
pub fn mii_id_empty(id: &MiiCreationId) -> bool {
    get_be32(id, 0) == 0 && get_be32(id, 4) == 0
}

/// Returns `true` when two creation IDs are byte-identical.
#[inline]
pub fn mii_same_id(a: &MiiCreationId, b: &MiiCreationId) -> bool {
    a == b
}

/// Returns the upper 4 flag bits of a creation ID (`MII_ID_NORMAL`, `MII_ID_DS`, `MII_ID_TEMP`).
#[inline]
pub fn mii_id_flags(id: &MiiCreationId) -> u32 {
    get_be32(id, 0) & 0xf000_0000
}

/// Returns seconds since `2006-01-01 00:00` encoded in `id` (4-second resolution).
#[inline]
pub fn mii_id_time(id: &MiiCreationId) -> u32 {
    (get_be32(id, 0) & 0x0fff_ffff) * 4
}

/// Computes the second creation-ID word from a 6-byte Wi-Fi MAC address.
pub fn mii_id_home(mac: &[u8; 6]) -> u32 {
    let mut sum = mac[0].wrapping_add(mac[1]).wrapping_add(mac[2]);
    if mac[0] != 0x00 || mac[1] != 0x17 || mac[2] != 0xab {
        sum &= 0x7f;
    }
    ((sum as u32) << 24) | ((mac[3] as u32) << 16) | ((mac[4] as u32) << 8) | (mac[5] as u32)
}

/// Builds a creation ID from Wii timebase `ticks` (60.75 MHz since 2000-01-01) and Wi-Fi `mac`.
pub fn mii_id_make(ticks: u64, mac: &[u8; 6]) -> MiiCreationId {
    let since = ticks.saturating_sub(TICKS_2006);
    let w0 = ((((since >> 2) / TICKS_PER_SEC) as u32) & 0x0fff_ffff) | MII_ID_NORMAL;
    let w1 = mii_id_home(mac);
    let mut id = [0u8; MII_ID_SIZE];
    put_be32(&mut id, 0, w0);
    put_be32(&mut id, 4, w1);
    id
}

#[inline]
pub(crate) fn is_home_id(id: &MiiCreationId, home: u32) -> bool {
    get_be32(id, 4) == home && (get_be32(id, 0) & MII_ID_DS) == 0
}

/// Returns `true` if `m` was created on the Wii with Wi-Fi MAC `mac` (not DS-created).
pub fn mii_is_home_with_mac(m: &Mii, mac: &[u8; 6]) -> bool {
    let home = mii_id_home(mac);
    home != 0 && is_home_id(&m.id, home)
}

/// Appends the big-endian CRC-16/XMODEM to a 74-byte `RawMii` to produce a 76-byte `StoreMii`.
pub fn mii_store(raw: &RawMii) -> StoreMii {
    let mut out = [0u8; MII_STORE_SIZE];
    out[..MII_SIZE].copy_from_slice(raw);
    put_be16(&mut out, MII_SIZE, mii_crc16(raw));
    out
}

/// Imports a 74-byte `.mii` or 76-byte `RFLStoreData` record.
///
/// Does not call `mii_check`; callers should validate before storing.
pub fn mii_import(file: &[u8]) -> MiiResult<Mii> {
    if file.len() != MII_SIZE && file.len() != MII_STORE_SIZE {
        return Err(MiiError::Arg);
    }
    if file.len() == MII_STORE_SIZE && mii_crc16(file) != 0 {
        return Err(MiiError::Crc);
    }
    let raw: &RawMii = file[..MII_SIZE].try_into().map_err(|_| MiiError::Arg)?;
    Ok(mii_unpack(raw))
}

impl Mii {
    /// Unpacks a 74-byte raw record.
    pub fn from_raw(raw: &RawMii) -> Self {
        mii_unpack(raw)
    }

    /// Packs this Mii into a 74-byte raw record.
    pub fn to_raw(&self) -> RawMii {
        mii_pack(self)
    }

    /// Packs this Mii into a 76-byte `RFLStoreData` record with CRC-16/XMODEM.
    pub fn to_store(&self) -> StoreMii {
        mii_store(&self.to_raw())
    }

    /// Imports from a 74-byte or 76-byte byte slice.
    pub fn from_bytes(file: &[u8]) -> MiiResult<Self> {
        mii_import(file)
    }

    /// Decodes the Mii's name as a UTF-8 `String`.
    pub fn name_string(&self) -> String {
        mii_get_name(&self.name, MII_NAME_UTF8_MAX)
    }

    /// Encodes `utf8` into `self.name` and returns the number of UTF-16 code units kept.
    pub fn set_name(&mut self, utf8: &str) -> usize {
        let (units, count) = mii_set_name(utf8);
        self.name = units;
        count
    }

    /// Decodes the creator's name as a UTF-8 `String`.
    pub fn creator_string(&self) -> String {
        mii_get_name(&self.creator, MII_NAME_UTF8_MAX)
    }

    /// Encodes `utf8` into `self.creator` and returns the number of UTF-16 code units kept.
    pub fn set_creator(&mut self, utf8: &str) -> usize {
        let (units, count) = mii_set_name(utf8);
        self.creator = units;
        count
    }

    /// Returns `true` if `sex` is `MII_FEMALE`.
    pub const fn is_female(&self) -> bool {
        self.sex == MII_FEMALE
    }

    /// Returns `true` if the creation ID is neither normal nor temporary.
    pub fn is_special(&self) -> bool {
        (mii_id_flags(&self.id) & (MII_ID_NORMAL | MII_ID_TEMP)) == 0
    }

    /// Returns `true` if the creation ID carries `MII_ID_TEMP`.
    pub fn is_temp_id(&self) -> bool {
        (mii_id_flags(&self.id) & MII_ID_TEMP) != 0
    }

    /// Validates this Mii against Wii RFL rules, returning `Err(MiiError::Invalid)` on failure.
    pub fn check(&self) -> MiiResult<()> {
        mii_check(self).map_err(|_| MiiError::Invalid)
    }

    /// Validates this Mii and returns the C `mii_check` failure reason on error.
    pub fn check_reason(&self) -> Result<(), &'static str> {
        mii_check(self)
    }

    /// Returns a default male Mii.
    pub fn default_male() -> Self {
        mii_default(MII_MALE as i32)
    }

    /// Returns a default female Mii.
    pub fn default_female() -> Self {
        mii_default(MII_FEMALE as i32)
    }

    /// Generates a random Mii with the given sex, age, and PRNG seed.
    pub fn random(sex: i32, age: i32, seed: &mut u32) -> Self {
        mii_random(sex, age, seed)
    }

    /// Returns `true` if this Mii was created on the Wii with Wi-Fi MAC `mac`.
    pub fn is_home_with_mac(&self, mac: &[u8; 6]) -> bool {
        mii_is_home_with_mac(self, mac)
    }
}
