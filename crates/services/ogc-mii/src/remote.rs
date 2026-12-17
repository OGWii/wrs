//! Wii Remote EEPROM Mii storage (`RFLiCtrlBuffer`: 10 slots, two redundant copies).

use crate::error::{MiiError, MiiResult};
use crate::record::{
    MII_ID_SIZE, MII_SIZE, Mii, MiiCreationId, RawMii, get_be16, get_be32, is_storable, mii_crc16,
    mii_id_empty, mii_pack, mii_unpack, put_be16, put_be32,
};

pub const MII_REMOTE_SLOTS: usize = 10;
pub const MII_REMOTE_ADDR: u32 = 0x0FCA;
pub const MII_REMOTE_BLOCK: usize = 0x2F0;

const RC_SECRET: usize = 0x004;
const RC_SLOTS: usize = 0x008;
const RC_DELETED: usize = 0x2EC;
const RC_CRC: usize = 0x2EE;
const MAGIC_RNCD: u32 = 0x524E_4344;

/// Transport abstraction for reading and writing Wii Remote EEPROM bytes.
pub trait RemoteTransport {
    /// Reads `out.len()` bytes starting at EEPROM address `addr`.
    fn read(&mut self, addr: u32, out: &mut [u8]) -> MiiResult<()>;

    /// Writes `data` starting at EEPROM address `addr`.
    fn write(&mut self, addr: u32, data: &[u8]) -> MiiResult<()>;
}

/// Unpacked view of the 10 Mii slots stored in a Wii Remote's EEPROM.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MiiRemote {
    pub raw: [RawMii; MII_REMOTE_SLOTS],
    pub secret: u16,
    pub copy: i8,
}

impl Default for MiiRemote {
    fn default() -> Self {
        Self {
            raw: [[0u8; MII_SIZE]; MII_REMOTE_SLOTS],
            secret: 0,
            copy: -1,
        }
    }
}

#[inline]
fn slot_id(raw: &RawMii) -> MiiCreationId {
    let mut id = [0u8; MII_ID_SIZE];
    id.copy_from_slice(&raw[0x18..0x20]);
    id
}

#[inline]
fn is_whole_block(block: &[u8]) -> bool {
    block.len() == MII_REMOTE_BLOCK && get_be32(block, 0) == MAGIC_RNCD && mii_crc16(block) == 0
}

impl MiiRemote {
    /// Parses both EEPROM copies (`2 * MII_REMOTE_BLOCK` bytes) into a `MiiRemote`.
    ///
    /// Drops slots marked deleted or failing Wii validation. Returns `MiiError::Format`
    /// if magic `"RNCD"` is present but neither copy passes CRC-16. Returns an empty
    /// `MiiRemote` (`copy = -1`) when neither copy has the magic header.
    pub fn parse(mem: &[u8]) -> MiiResult<Self> {
        if mem.len() < 2 * MII_REMOTE_BLOCK {
            return Err(MiiError::Arg);
        }

        let mut r = Self::default();
        for c in 0..2usize {
            let b = &mem[c * MII_REMOTE_BLOCK..(c + 1) * MII_REMOTE_BLOCK];
            if !is_whole_block(b) {
                continue;
            }
            r.copy = c as i8;
            r.secret = get_be16(b, RC_SECRET) & 0x3ff;
            let deleted = get_be16(b, RC_DELETED) & 0x3ff;

            for i in 0..MII_REMOTE_SLOTS {
                let src = &b[RC_SLOTS + i * MII_SIZE..RC_SLOTS + (i + 1) * MII_SIZE];
                r.raw[i].copy_from_slice(src);
                let m = mii_unpack(&r.raw[i]);
                if ((deleted >> i) & 1) != 0 || !is_storable(&m) {
                    r.raw[i].fill(0);
                    r.secret &= !(1u16 << i);
                }
            }
            return Ok(r);
        }

        if get_be32(mem, 0) == MAGIC_RNCD || get_be32(mem, MII_REMOTE_BLOCK) == MAGIC_RNCD {
            return Err(MiiError::Format);
        }
        Ok(r)
    }

    /// Serializes one `MII_REMOTE_BLOCK`-byte `"RNCD"` copy with CRC-16/XMODEM.
    pub fn build(&self) -> [u8; MII_REMOTE_BLOCK] {
        let mut block = [0u8; MII_REMOTE_BLOCK];
        put_be32(&mut block, 0, MAGIC_RNCD);
        put_be16(&mut block, RC_SECRET, self.secret & 0x3ff);
        for i in 0..MII_REMOTE_SLOTS {
            block[RC_SLOTS + i * MII_SIZE..RC_SLOTS + (i + 1) * MII_SIZE]
                .copy_from_slice(&self.raw[i]);
        }
        let crc = mii_crc16(&block[..RC_CRC]);
        put_be16(&mut block, RC_CRC, crc);
        block
    }

    /// Unpacks the Mii in `slot` (`0..10`), or returns `MiiError::Empty`.
    pub fn get(&self, slot: usize) -> MiiResult<Mii> {
        if slot >= MII_REMOTE_SLOTS {
            return Err(MiiError::Arg);
        }
        if mii_id_empty(&slot_id(&self.raw[slot])) {
            return Err(MiiError::Empty);
        }
        Ok(mii_unpack(&self.raw[slot]))
    }

    /// Returns the first free slot index in `0..10`, or `MiiError::Full`.
    pub fn free_slot(&self) -> MiiResult<usize> {
        for i in 0..MII_REMOTE_SLOTS {
            if mii_id_empty(&slot_id(&self.raw[i])) {
                return Ok(i);
            }
        }
        Err(MiiError::Full)
    }

    /// Stores a copy of `m` into `slot`, clearing `favorite` and its `secret` bit.
    pub fn put(&mut self, slot: usize, m: &Mii) -> MiiResult<()> {
        if slot >= MII_REMOTE_SLOTS {
            return Err(MiiError::Arg);
        }
        if !is_storable(m) {
            return Err(MiiError::Invalid);
        }
        let mut copy = *m;
        copy.favorite = 0;
        self.raw[slot] = mii_pack(&copy);
        self.secret &= !(1u16 << slot);
        Ok(())
    }

    /// Clears `slot` and its `secret` bit. Returns `MiiError::Empty` if already empty.
    pub fn remove(&mut self, slot: usize) -> MiiResult<()> {
        if slot >= MII_REMOTE_SLOTS {
            return Err(MiiError::Arg);
        }
        if mii_id_empty(&slot_id(&self.raw[slot])) {
            return Err(MiiError::Empty);
        }
        self.raw[slot].fill(0);
        self.secret &= !(1u16 << slot);
        Ok(())
    }

    /// Reads both raw EEPROM copies (`2 * MII_REMOTE_BLOCK` bytes) via `transport`.
    pub fn read_raw_with(
        transport: &mut impl RemoteTransport,
    ) -> MiiResult<[u8; 2 * MII_REMOTE_BLOCK]> {
        read_raw_with(transport)
    }

    /// Reads and parses Wii Remote Mii slots via `transport`.
    pub fn read_with(transport: &mut impl RemoteTransport) -> MiiResult<Self> {
        read_with(transport)
    }

    /// Writes both EEPROM copies safely via `transport`, writing the broken copy first
    /// and verifying each copy by readback.
    pub fn write_with(&self, transport: &mut impl RemoteTransport) -> MiiResult<()> {
        write_with(transport, self)
    }
}

/// Reads both raw EEPROM copies (`2 * MII_REMOTE_BLOCK` bytes) from `MII_REMOTE_ADDR`.
pub fn read_raw_with(
    transport: &mut impl RemoteTransport,
) -> MiiResult<[u8; 2 * MII_REMOTE_BLOCK]> {
    let mut mem = [0u8; 2 * MII_REMOTE_BLOCK];
    transport.read(MII_REMOTE_ADDR, &mut mem)?;
    Ok(mem)
}

/// Reads and parses a `MiiRemote` from `MII_REMOTE_ADDR` via `transport`.
pub fn read_with(transport: &mut impl RemoteTransport) -> MiiResult<MiiRemote> {
    let mem = read_raw_with(transport)?;
    MiiRemote::parse(&mem)
}

/// Writes `r` to both EEPROM copies, writing the non-whole copy first and verifying each readback.
pub fn write_with(transport: &mut impl RemoteTransport, r: &MiiRemote) -> MiiResult<()> {
    let mut mem = read_raw_with(transport)?;
    let first =
        if is_whole_block(&mem[..MII_REMOTE_BLOCK]) && !is_whole_block(&mem[MII_REMOTE_BLOCK..]) {
            1usize
        } else {
            0usize
        };
    let block = r.build();
    for k in 0..2usize {
        let copy_idx = first ^ k;
        let addr = MII_REMOTE_ADDR + (copy_idx * MII_REMOTE_BLOCK) as u32;
        transport.write(addr, &block)?;
        transport.read(addr, &mut mem[..MII_REMOTE_BLOCK])?;
        if mem[..MII_REMOTE_BLOCK] != block[..] {
            return Err(MiiError::Verify);
        }
    }
    Ok(())
}
