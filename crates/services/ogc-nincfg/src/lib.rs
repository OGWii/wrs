//! Fixed-width, big-endian Nintendont launch configuration (versions 10 and 11).
//!
//! This codec handles the bytes only. It does not select a boot transport,
//! resolve paths, or launch a loader. In particular, the pinned Nintendont
//! accepts version 10 through its file migration, not through its v11
//! argument handoff. See the crate README for the exact upstream revisions.

#![no_std]
#![forbid(unsafe_code)]

/// Size of the 32-bit PowerPC C layout of a v10 or v11 record.
pub const ENCODED_LEN: usize = 548;
/// Capacity of either fixed path field, including its terminating NUL.
pub const PATH_CAPACITY: usize = 255;
/// Both player-count and current Wii U GamePad slot fields permit 0 through 4.
pub const MAX_PADS: u32 = 4;

/// Version 11's Hybrid EXI configuration flag.
pub const HYBRID_EXI: u32 = 1 << 20;

const MAGIC: u32 = 0x0107_0cf6;
const CONFIG: usize = 8;
const VIDEO_MODE: usize = 12;
const LANGUAGE: usize = 16;
const GAME_PATH: usize = 20;
const CHEAT_PATH: usize = GAME_PATH + PATH_CAPACITY;
const PADDING: usize = CHEAT_PATH + PATH_CAPACITY;
const MAX_PADS_OFFSET: usize = PADDING + 2;
const GAME_ID: usize = MAX_PADS_OFFSET + 4;
const OPTIONS: usize = GAME_ID + 4;
const GAMEPAD_SLOT: usize = OPTIONS + 4;

/// Versions emitted by the supported upstream revisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Version {
    /// The pinned USB Loader GX emits this for Nintendont revision 6.493+.
    V10 = 10,
    /// The pinned current Nintendont argument handoff requires this version.
    V11 = 11,
}

/// Identifies an invalid path field in a wire record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathField {
    Game,
    Cheat,
}

/// A configuration record cannot be represented or safely consumed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Length { actual: usize },
    InvalidMagic(u32),
    UnsupportedVersion(u32),
    UnterminatedPath(PathField),
    InvalidMaxPads(u32),
    InvalidGamepadSlot(u32),
}

/// A path passed to the C loader as a bounded NUL-terminated byte string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NinPath([u8; PATH_CAPACITY]);

/// A caller-supplied path cannot fit in a Nintendont string field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    TooLong { actual: usize },
    InteriorNul,
}

impl NinPath {
    /// An empty C string with a zeroed tail.
    pub const EMPTY: Self = Self([0; PATH_CAPACITY]);

    /// Construct a path from bytes **without** a terminating NUL.
    pub fn new(bytes: &[u8]) -> Result<Self, PathError> {
        if bytes.len() >= PATH_CAPACITY {
            return Err(PathError::TooLong {
                actual: bytes.len(),
            });
        }
        if bytes.contains(&0) {
            return Err(PathError::InteriorNul);
        }
        let mut path = Self::EMPTY;
        path.0[..bytes.len()].copy_from_slice(bytes);
        Ok(path)
    }

    /// Return path bytes excluding the first NUL and everything after it.
    ///
    /// Paths are not required to be UTF-8 by the wire format.
    pub fn as_bytes(&self) -> &[u8] {
        self.as_c_str().to_bytes()
    }

    /// Get the NUL-terminated path for C-style consumers.
    pub fn as_c_str(&self) -> &core::ffi::CStr {
        // The only constructors maintain the NUL invariant.
        core::ffi::CStr::from_bytes_until_nul(&self.0).expect("NinPath invariant")
    }

    fn decode(bytes: &[u8; ENCODED_LEN], offset: usize, field: PathField) -> Result<Self, Error> {
        let raw: [u8; PATH_CAPACITY] = array_at(bytes, offset);
        if !raw.contains(&0) {
            return Err(Error::UnterminatedPath(field));
        }
        Ok(Self(raw))
    }
}

/// Decoded configuration with the original flag words, path tails and padding.
///
/// The type is not a memory-mapped C structure. Use the codec at byte
/// boundaries. It round-trips whole records, including unknown flag bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NinConfig {
    pub version: Version,
    /// Raw option bitset. Unknown flags are preserved.
    pub config: u32,
    /// Raw video flags/mode word. Unknown bits are preserved.
    pub video_mode: u32,
    /// Raw language word; upstream uses `u32::MAX` for automatic selection.
    pub language: u32,
    pub game_path: NinPath,
    pub cheat_path: NinPath,
    pub max_pads: u32,
    /// The first four game ID bytes, in on-disc order.
    pub game_id: [u8; 4],
    pub mem_card_blocks: u8,
    pub video_scale: i8,
    pub video_offset: i8,
    pub network_profile: u8,
    pub wii_u_gamepad_slot: u32,
    padding: [u8; 2],
}

impl Default for NinConfig {
    /// Match the default v11 configuration Nintendont creates without a file.
    fn default() -> Self {
        Self {
            version: Version::V11,
            config: 0,
            video_mode: 0,
            language: u32::MAX,
            game_path: NinPath::EMPTY,
            cheat_path: NinPath::EMPTY,
            max_pads: MAX_PADS,
            game_id: [0; 4],
            mem_card_blocks: 2,
            video_scale: 0,
            video_offset: 0,
            network_profile: 0,
            wii_u_gamepad_slot: 0,
            padding: [0; 2],
        }
    }
}

impl NinConfig {
    /// Decode one exact record; never ignore a trailing payload or require alignment.
    ///
    /// Version 10 can contain a stale Wii U GamePad slot; use
    /// [Self::migrate_v10_to_v11] before interpreting it for the current loader.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let bytes: &[u8; ENCODED_LEN] = bytes.try_into().map_err(|_| Error::Length {
            actual: bytes.len(),
        })?;
        let magic = u32_at(bytes, 0);
        if magic != MAGIC {
            return Err(Error::InvalidMagic(magic));
        }
        let version = match u32_at(bytes, 4) {
            10 => Version::V10,
            11 => Version::V11,
            other => return Err(Error::UnsupportedVersion(other)),
        };
        let opts: [u8; 4] = array_at(bytes, OPTIONS);
        let config = Self {
            version,
            config: u32_at(bytes, CONFIG),
            video_mode: u32_at(bytes, VIDEO_MODE),
            language: u32_at(bytes, LANGUAGE),
            game_path: NinPath::decode(bytes, GAME_PATH, PathField::Game)?,
            cheat_path: NinPath::decode(bytes, CHEAT_PATH, PathField::Cheat)?,
            max_pads: u32_at(bytes, MAX_PADS_OFFSET),
            game_id: array_at(bytes, GAME_ID),
            mem_card_blocks: opts[0],
            video_scale: i8::from_ne_bytes([opts[1]]),
            video_offset: i8::from_ne_bytes([opts[2]]),
            network_profile: opts[3],
            wii_u_gamepad_slot: u32_at(bytes, GAMEPAD_SLOT),
            padding: array_at(bytes, PADDING),
        };
        config.validate()?;
        Ok(config)
    }

    /// Encode the selected version, checking all version-specific bounds.
    pub fn encode(&self) -> Result<[u8; ENCODED_LEN], Error> {
        self.validate()?;
        let mut bytes = [0; ENCODED_LEN];
        put(&mut bytes, 0, MAGIC.to_be_bytes());
        put(&mut bytes, 4, (self.version as u32).to_be_bytes());
        put(&mut bytes, CONFIG, self.config.to_be_bytes());
        put(&mut bytes, VIDEO_MODE, self.video_mode.to_be_bytes());
        put(&mut bytes, LANGUAGE, self.language.to_be_bytes());
        put(&mut bytes, GAME_PATH, self.game_path.0);
        put(&mut bytes, CHEAT_PATH, self.cheat_path.0);
        put(&mut bytes, PADDING, self.padding);
        put(&mut bytes, MAX_PADS_OFFSET, self.max_pads.to_be_bytes());
        put(&mut bytes, GAME_ID, self.game_id);
        put(
            &mut bytes,
            OPTIONS,
            [
                self.mem_card_blocks,
                self.video_scale.to_ne_bytes()[0],
                self.video_offset.to_ne_bytes()[0],
                self.network_profile,
            ],
        );
        put(
            &mut bytes,
            GAMEPAD_SLOT,
            self.wii_u_gamepad_slot.to_be_bytes(),
        );
        Ok(bytes)
    }

    /// Apply the pinned Nintendont's v10 disk migration.
    ///
    /// Clears the newly assigned Hybrid EXI flag and normalizes a stale
    /// Wii U GamePad slot to zero. An already-v11 record is left alone.
    pub fn migrate_v10_to_v11(&mut self) {
        if self.version == Version::V10 {
            self.version = Version::V11;
            self.config &= !HYBRID_EXI;
            if self.wii_u_gamepad_slot > MAX_PADS {
                self.wii_u_gamepad_slot = 0;
            }
        }
    }

    fn validate(&self) -> Result<(), Error> {
        if self.max_pads > MAX_PADS {
            return Err(Error::InvalidMaxPads(self.max_pads));
        }
        if self.version == Version::V11 && self.wii_u_gamepad_slot > MAX_PADS {
            return Err(Error::InvalidGamepadSlot(self.wii_u_gamepad_slot));
        }
        Ok(())
    }
}

fn array_at<const N: usize>(src: &[u8; ENCODED_LEN], offset: usize) -> [u8; N] {
    let mut bytes = [0; N];
    bytes.copy_from_slice(&src[offset..offset + N]);
    bytes
}

fn u32_at(src: &[u8; ENCODED_LEN], offset: usize) -> u32 {
    u32::from_be_bytes(array_at(src, offset))
}

fn put<const N: usize>(dst: &mut [u8; ENCODED_LEN], offset: usize, value: [u8; N]) {
    dst[offset..offset + N].copy_from_slice(&value);
}
