//! Mii database (`RFL_DB.dat`): 100 plaza slots and the 10,000-entry hidden database.

use alloc::vec::Vec;

use crate::error::{MiiError, MiiResult};
use crate::record::{
    MII_ID_SIZE, MII_SIZE, Mii, MiiCreationId, RawMii, get_be16, get_be32, is_home_id, is_storable,
    mii_crc16, mii_id_empty, mii_pack, mii_same_id, mii_unpack, put_be16, put_be32,
};

pub const MII_DB_SLOTS: usize = 100;
pub const MII_HIDDEN_SLOTS: usize = 10_000;
pub const MII_DB_FILE_SIZE: usize = 0xBE6C0;

const DB_ISOLATION: usize = 0x1CEC;
const DB_HIDDEN: usize = 0x1D00;
const DB_HEAD: usize = 0x1D04;
const DB_TAIL: usize = 0x1D06;
const DB_NODES: usize = 0x1D08;
pub(crate) const DB_CRC: usize = 0x1F1DE;
pub(crate) const DB_SIZE: usize = 0x1F1E0;
pub(crate) const DB_HDATA: usize = 0x1F1E0;
const NODE_SIZE: usize = 12;
pub(crate) const HMII_SIZE: usize = 0x40;

const MAGIC_RNOD: u32 = 0x524E_4F44;
const MAGIC_RNHD: u32 = 0x524E_4844;

/// Storage backend abstraction for `RFL_DB.dat` (`load_with`, `save_with`, `read_slot_with`).
pub trait MiiDbStorage {
    /// Open file handle returned by `open_read` / `open_rw`.
    type Handle;

    /// Opens `RFL_DB.dat` for reading and checks that its size is `MII_DB_FILE_SIZE`.
    fn open_read(&mut self) -> MiiResult<Self::Handle>;

    /// Opens `RFL_DB.dat` for read/write and checks that its size is `MII_DB_FILE_SIZE`.
    fn open_rw(&mut self) -> MiiResult<Self::Handle>;

    /// Reads `out.len()` bytes at byte `offset`. Short reads must return `Err(MiiError::Io)`.
    fn read_at(&mut self, handle: &mut Self::Handle, offset: u32, out: &mut [u8]) -> MiiResult<()>;

    /// Writes `data` at byte `offset`. Short writes must return `Err(MiiError::Io)`.
    fn write_at(&mut self, handle: &mut Self::Handle, offset: u32, data: &[u8]) -> MiiResult<()>;

    /// Closes `handle`.
    fn close(&mut self, handle: Self::Handle) -> MiiResult<()>;
}

/// In-memory view of `/shared2/menu/FaceLib/RFL_DB.dat`.
#[derive(Clone, Debug)]
pub struct MiiDb {
    file: Vec<u8>,
    pub home: u32,
    loaded_crc: u16,
    writing: bool,
    dirty: [u8; MII_HIDDEN_SLOTS / 8],
}

fn alloc_zeroed(len: usize) -> MiiResult<Vec<u8>> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(len).map_err(|_| MiiError::Mem)?;
    buf.resize(len, 0);
    Ok(buf)
}

#[inline]
fn s15(word: u16) -> i32 {
    let v = (word & 0x7fff) as i32;
    if (v & 0x4000) != 0 { v - 0x8000 } else { v }
}

#[inline]
fn in_table(v: i32) -> i32 {
    if (0..MII_HIDDEN_SLOTS as i32).contains(&v) {
        v
    } else {
        -1
    }
}

#[inline]
fn slot_offset(slot: usize) -> usize {
    4 + slot * MII_SIZE
}

#[inline]
fn node_offset(index: usize) -> usize {
    DB_NODES + index * NODE_SIZE
}

#[inline]
fn hdata_offset(index: usize) -> usize {
    DB_HDATA + index * HMII_SIZE
}

fn check_header_and_crc(head_part: &[u8]) -> MiiResult<()> {
    if head_part.len() < DB_SIZE {
        return Err(MiiError::Format);
    }
    if get_be32(head_part, 0) != MAGIC_RNOD
        || get_be32(head_part, DB_HIDDEN) != MAGIC_RNHD
        || mii_crc16(&head_part[..DB_SIZE]) != 0
    {
        return Err(MiiError::Format);
    }
    Ok(())
}

/// Borrow the 100 plaza records, including empty slots, without copying the database.
/// Checks the file size, header and checksum. Hidden list validation is only
/// required for full database operations. Use [`MiiDb::attach`] for those.
pub fn mii_visible_slots(file: &[u8]) -> MiiResult<&[RawMii]> {
    if file.len() != MII_DB_FILE_SIZE {
        return Err(MiiError::Format);
    }
    check_header_and_crc(file)?;
    Ok(file[slot_offset(0)..slot_offset(MII_DB_SLOTS)]
        .as_chunks::<MII_SIZE>()
        .0)
}

impl MiiDb {
    /// Validates an in-memory `MII_DB_FILE_SIZE`-byte `RFL_DB.dat` image and attaches to it.
    pub fn attach(file: Vec<u8>) -> MiiResult<Self> {
        mii_visible_slots(&file)?;
        let loaded_crc = get_be16(&file, DB_CRC);
        let db = Self {
            file,
            home: 0,
            loaded_crc,
            writing: false,
            dirty: [0; MII_HIDDEN_SLOTS / 8],
        };
        if !db.links_ok() {
            return Err(MiiError::Format);
        }
        Ok(db)
    }

    /// Creates a blank valid `RFL_DB.dat` buffer in memory for unit tests and tools.
    pub fn new_empty_for_test() -> Self {
        let mut file = alloc::vec![0u8; MII_DB_FILE_SIZE];
        put_be32(&mut file, 0, MAGIC_RNOD);
        put_be32(&mut file, DB_HIDDEN, MAGIC_RNHD);
        put_be16(&mut file, DB_HEAD, 0xffff);
        put_be16(&mut file, DB_TAIL, 0xffff);
        for i in 0..MII_HIDDEN_SLOTS {
            let off = node_offset(i);
            put_be16(&mut file, off + 8, 0x7fff);
            put_be16(&mut file, off + 10, 0x7fff);
        }
        let crc = mii_crc16(&file[..DB_CRC]);
        put_be16(&mut file, DB_CRC, crc);
        Self {
            file,
            home: 0,
            loaded_crc: crc,
            writing: false,
            dirty: [0; MII_HIDDEN_SLOTS / 8],
        }
    }

    /// Returns the CRC-16 observed when the database was loaded or last saved.
    pub const fn loaded_crc(&self) -> u16 {
        self.loaded_crc
    }

    /// Returns `true` if a previous save was interrupted before completing.
    pub const fn is_writing(&self) -> bool {
        self.writing
    }

    /// Returns the 1,250-byte dirty bitmask for hidden database slots.
    pub const fn dirty_bits(&self) -> &[u8; MII_HIDDEN_SLOTS / 8] {
        &self.dirty
    }

    /// Returns `true` if hidden slot `index` has unwritten data changes.
    pub fn is_dirty(&self, index: usize) -> bool {
        index < MII_HIDDEN_SLOTS && ((self.dirty[index >> 3] >> (index & 7)) & 1) != 0
    }

    /// Returns the underlying `MII_DB_FILE_SIZE`-byte database slice.
    pub fn as_bytes(&self) -> &[u8] {
        &self.file
    }

    /// Consumes the database handle and returns the underlying byte vector.
    pub fn into_bytes(self) -> Vec<u8> {
        self.file
    }

    /// Sets the home Wii ID word (`mii_id_home`).
    pub fn set_home(&mut self, home: u32) {
        self.home = home;
    }

    fn slot_slice(&self, slot: usize) -> &[u8] {
        let off = slot_offset(slot);
        &self.file[off..off + MII_SIZE]
    }

    fn slot_slice_mut(&mut self, slot: usize) -> &mut [u8] {
        let off = slot_offset(slot);
        &mut self.file[off..off + MII_SIZE]
    }

    fn slot_id(&self, slot: usize) -> MiiCreationId {
        let off = slot_offset(slot) + 0x18;
        let mut id = [0u8; MII_ID_SIZE];
        id.copy_from_slice(&self.file[off..off + MII_ID_SIZE]);
        id
    }

    fn node_id(&self, index: usize) -> MiiCreationId {
        let off = node_offset(index);
        let mut id = [0u8; MII_ID_SIZE];
        id.copy_from_slice(&self.file[off..off + MII_ID_SIZE]);
        id
    }

    fn node_next_raw(&self, index: usize) -> i32 {
        in_table(s15(get_be16(&self.file, node_offset(index) + 8)))
    }

    fn node_prev_raw(&self, index: usize) -> i32 {
        in_table(s15(get_be16(&self.file, node_offset(index) + 10)))
    }

    fn set_next(&mut self, index: usize, next: i32) {
        let off = node_offset(index) + 8;
        let cur = get_be16(&self.file, off);
        put_be16(
            &mut self.file,
            off,
            (cur & 0x8000) | ((next as u16) & 0x7fff),
        );
    }

    fn set_prev(&mut self, index: usize, prev: i32) {
        let off = node_offset(index) + 10;
        let cur = get_be16(&self.file, off);
        put_be16(
            &mut self.file,
            off,
            (cur & 0x8000) | ((prev as u16) & 0x7fff),
        );
    }

    fn head(&self) -> i32 {
        get_be16(&self.file, DB_HEAD) as i16 as i32
    }

    fn tail(&self) -> i32 {
        get_be16(&self.file, DB_TAIL) as i16 as i32
    }

    fn set_head(&mut self, index: i32) {
        put_be16(&mut self.file, DB_HEAD, index as u16);
    }

    fn set_tail(&mut self, index: i32) {
        put_be16(&mut self.file, DB_TAIL, index as u16);
    }

    fn seal(&mut self) {
        let crc = mii_crc16(&self.file[..DB_CRC]);
        put_be16(&mut self.file, DB_CRC, crc);
    }

    fn clear_node(&mut self, index: usize) {
        let off = node_offset(index);
        self.file[off..off + NODE_SIZE].fill(0);
        put_be16(&mut self.file, off + 8, 0x7fff);
        put_be16(&mut self.file, off + 10, 0x7fff);
    }

    fn unlink_hidden(&mut self, index: usize) {
        let prev = self.node_prev_raw(index);
        let next = self.node_next_raw(index);

        if prev >= 0 {
            self.set_next(prev as usize, next);
        }
        if next >= 0 {
            self.set_prev(next as usize, prev);
        }
        if self.head() == index as i32 {
            self.set_head(next);
        }
        if self.tail() == index as i32 {
            self.set_tail(prev);
        }
        self.clear_node(index);
    }

    fn links_ok(&self) -> bool {
        let h = self.head();
        let t = self.tail();
        if !(-1..MII_HIDDEN_SLOTS as i32).contains(&h)
            || !(-1..MII_HIDDEN_SLOTS as i32).contains(&t)
        {
            return false;
        }

        let mut used = 0usize;
        for i in 0..MII_HIDDEN_SLOTS {
            let off = node_offset(i);
            let nx = s15(get_be16(&self.file, off + 8));
            let pv = s15(get_be16(&self.file, off + 10));
            if !(-1..MII_HIDDEN_SLOTS as i32).contains(&nx)
                || !(-1..MII_HIDDEN_SLOTS as i32).contains(&pv)
            {
                return false;
            }
            if !mii_id_empty(&self.node_id(i)) {
                used += 1;
            }
        }

        let mut seen = [0u8; MII_HIDDEN_SLOTS / 8];
        let mut prev = -1i32;
        let mut n = 0usize;
        let mut cur = h;

        while cur >= 0 {
            let idx = cur as usize;
            if mii_id_empty(&self.node_id(idx))
                || ((seen[idx >> 3] >> (idx & 7)) & 1) != 0
                || self.node_prev_raw(idx) != prev
            {
                return false;
            }
            seen[idx >> 3] |= 1u8 << (idx & 7);
            prev = cur;
            n += 1;
            cur = self.node_next_raw(idx);
        }

        prev == t && n == used
    }

    fn hidden_ok(&self, index: usize) -> bool {
        index < MII_HIDDEN_SLOTS && !mii_id_empty(&self.node_id(index))
    }

    /// Reads Mii from plaza `slot` (`0..100`). Returns `MiiError::Empty` if vacant.
    pub fn get(&self, slot: usize) -> MiiResult<Mii> {
        if slot >= MII_DB_SLOTS {
            return Err(MiiError::Arg);
        }
        if mii_id_empty(&self.slot_id(slot)) {
            return Err(MiiError::Empty);
        }
        let raw: &RawMii = self
            .slot_slice(slot)
            .try_into()
            .map_err(|_| MiiError::Format)?;
        Ok(mii_unpack(raw))
    }

    /// Counts occupied slots in the 100-slot plaza.
    pub fn count(&self) -> usize {
        (0..MII_DB_SLOTS)
            .filter(|&i| !mii_id_empty(&self.slot_id(i)))
            .count()
    }

    /// Returns the first free slot in `0..100`, or `MiiError::Full`.
    pub fn free_slot(&self) -> MiiResult<usize> {
        for i in 0..MII_DB_SLOTS {
            if mii_id_empty(&self.slot_id(i)) {
                return Ok(i);
            }
        }
        Err(MiiError::Full)
    }

    /// Finds the plaza slot holding creation ID `id`, or `MiiError::Empty`.
    pub fn find(&self, id: &MiiCreationId) -> MiiResult<usize> {
        if mii_id_empty(id) {
            return Err(MiiError::Empty);
        }
        for i in 0..MII_DB_SLOTS {
            if mii_same_id(&self.slot_id(i), id) {
                return Ok(i);
            }
        }
        Err(MiiError::Empty)
    }

    /// Stores a copy of `m` into plaza `slot`, applying RFL foreign-Mii and hidden-DB rules.
    pub fn put(&mut self, slot: usize, m: &Mii) -> MiiResult<()> {
        if slot >= MII_DB_SLOTS {
            return Err(MiiError::Arg);
        }
        if !is_storable(m) {
            return Err(MiiError::Invalid);
        }
        if let Ok(other) = self.find(&m.id)
            && other != slot
        {
            return Err(MiiError::Exists);
        }
        let mut copy = *m;
        if self.home != 0 && !is_home_id(&copy.id, self.home) {
            copy.local_only = 1;
        }
        let packed = mii_pack(&copy);
        self.slot_slice_mut(slot).copy_from_slice(&packed);
        if let Ok(h) = self.hidden_find(&copy.id) {
            self.unlink_hidden(h);
        }
        self.seal();
        Ok(())
    }

    /// Stores a copy of `m` into the first free plaza slot and returns its index.
    pub fn add(&mut self, m: &Mii) -> MiiResult<usize> {
        if !is_storable(m) {
            return Err(MiiError::Invalid);
        }
        if self.find(&m.id).is_ok() {
            return Err(MiiError::Exists);
        }
        let slot = self.free_slot()?;
        self.put(slot, m)?;
        Ok(slot)
    }

    /// Clears plaza `slot`. Returns `MiiError::Empty` if already empty.
    pub fn remove(&mut self, slot: usize) -> MiiResult<()> {
        if slot >= MII_DB_SLOTS {
            return Err(MiiError::Arg);
        }
        if mii_id_empty(&self.slot_id(slot)) {
            return Err(MiiError::Empty);
        }
        self.slot_slice_mut(slot).fill(0);
        self.seal();
        Ok(())
    }

    /// Returns `true` if the database-wide isolation (no mingling) flag is set.
    pub fn isolated(&self) -> bool {
        (get_be32(&self.file, DB_ISOLATION) & 0x8000_0000) != 0
    }

    /// Returns the first (oldest) occupied hidden-database index, if any.
    pub fn hidden_first(&self) -> Option<usize> {
        let h = self.head();
        if h >= 0 { Some(h as usize) } else { None }
    }

    /// Returns the next newer occupied hidden-database index after `index`, if any.
    pub fn hidden_next(&self, index: usize) -> Option<usize> {
        if !self.hidden_ok(index) {
            return None;
        }
        let next = self.node_next_raw(index);
        if next >= 0 { Some(next as usize) } else { None }
    }

    /// Counts occupied entries in the hidden database by walking the linked list.
    pub fn hidden_count(&self) -> usize {
        let mut n = 0usize;
        let mut cur = self.hidden_first();
        while let Some(idx) = cur {
            if n >= MII_HIDDEN_SLOTS {
                break;
            }
            n += 1;
            cur = self.hidden_next(idx);
        }
        n
    }

    /// Finds the hidden-database index holding `id`, or `MiiError::Empty`.
    pub fn hidden_find(&self, id: &MiiCreationId) -> MiiResult<usize> {
        if mii_id_empty(id) {
            return Err(MiiError::Empty);
        }
        for i in 0..MII_HIDDEN_SLOTS {
            if mii_same_id(&self.node_id(i), id) {
                return Ok(i);
            }
        }
        Err(MiiError::Empty)
    }

    /// Reads the hidden-database entry at `index` (birthday, favourite, and creator are zeroed).
    pub fn hidden_get(&self, index: usize) -> MiiResult<Mii> {
        if index >= MII_HIDDEN_SLOTS {
            return Err(MiiError::Arg);
        }
        if !self.hidden_ok(index) {
            return Err(MiiError::Empty);
        }
        let h_off = hdata_offset(index);
        let h = &self.file[h_off..h_off + HMII_SIZE];
        let nid = self.node_id(index);
        if h[0x18..0x20] != nid {
            return Err(MiiError::Format);
        }
        let mut raw = [0u8; MII_SIZE];
        raw[..0x36].copy_from_slice(&h[..0x36]);
        Ok(mii_unpack(&raw))
    }

    fn mark_dirty(&mut self, index: usize) {
        self.dirty[index >> 3] |= 1u8 << (index & 7);
    }

    /// Adds or updates a Mii in the hidden database, evicting the oldest if all 10,000 are full.
    pub fn hidden_put(&mut self, m: &Mii) -> MiiResult<usize> {
        if !is_storable(m) || m.local_only != 0 {
            return Err(MiiError::Invalid);
        }
        if self.find(&m.id).is_ok() {
            return Err(MiiError::Exists);
        }

        let index = match self.hidden_find(&m.id) {
            Ok(existing) => existing,
            Err(MiiError::Empty) => {
                let free = (0..MII_HIDDEN_SLOTS).find(|&i| mii_id_empty(&self.node_id(i)));
                let i = match free {
                    Some(i) => i,
                    None => {
                        let oldest = self.head();
                        if oldest < 0 {
                            return Err(MiiError::Format);
                        }
                        let oldest_idx = oldest as usize;
                        self.unlink_hidden(oldest_idx);
                        oldest_idx
                    }
                };
                let t = self.tail();
                self.clear_node(i);
                self.set_prev(i, t);
                self.set_next(i, -1);
                if t >= 0 {
                    self.set_next(t as usize, i as i32);
                } else {
                    self.set_head(i as i32);
                }
                self.set_tail(i as i32);
                i
            }
            Err(err) => return Err(err),
        };

        let mut raw = mii_pack(m);
        let w0 = get_be16(&raw, 0) & !0x3fe1u16;
        put_be16(&mut raw, 0, w0);

        let h_off = hdata_offset(index);
        self.file[h_off..h_off + 0x36].copy_from_slice(&raw[..0x36]);
        self.file[h_off + 0x36..h_off + HMII_SIZE].fill(0);
        self.mark_dirty(index);

        let n_off = node_offset(index);
        self.file[n_off..n_off + MII_ID_SIZE].copy_from_slice(&m.id);
        let w8 = (get_be16(&self.file, n_off + 8) & 0x7fff) | if m.sex != 0 { 0x8000 } else { 0 };
        put_be16(&mut self.file, n_off + 8, w8);
        self.seal();
        Ok(index)
    }

    /// Unlinks and clears hidden-database entry `index`.
    pub fn hidden_remove(&mut self, index: usize) -> MiiResult<()> {
        if index >= MII_HIDDEN_SLOTS {
            return Err(MiiError::Arg);
        }
        if !self.hidden_ok(index) {
            return Err(MiiError::Empty);
        }
        self.unlink_hidden(index);
        self.seal();
        Ok(())
    }

    /// Loads `RFL_DB.dat` through `storage`, setting `home` to the given console home word.
    pub fn load_with(storage: &mut impl MiiDbStorage, home: u32) -> MiiResult<Self> {
        let mut handle = storage.open_read()?;
        let mut file = match alloc_zeroed(MII_DB_FILE_SIZE) {
            Ok(buf) => buf,
            Err(err) => {
                let _ = storage.close(handle);
                return Err(err);
            }
        };
        let read_res = storage.read_at(&mut handle, 0, &mut file);
        let _ = storage.close(handle);
        read_res?;

        let mut db = Self::attach(file)?;
        db.home = home;
        Ok(db)
    }

    fn hidden_runs<S: MiiDbStorage>(
        &self,
        storage: &mut S,
        handle: &mut S::Handle,
        check: &mut [u8],
        verify: bool,
    ) -> MiiResult<()> {
        let mut i = 0usize;
        while i < MII_HIDDEN_SLOTS {
            if !self.is_dirty(i) {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < MII_HIDDEN_SLOTS && self.is_dirty(j) && (j - i + 1) * HMII_SIZE <= DB_SIZE {
                j += 1;
            }
            let len = (j - i) * HMII_SIZE;
            let off = hdata_offset(i);
            let slice = &self.file[off..off + len];
            if !verify {
                storage.write_at(handle, off as u32, slice)?;
            } else {
                storage.read_at(handle, off as u32, &mut check[..len])?;
                if &check[..len] != slice {
                    return Err(MiiError::Verify);
                }
            }
            i = j;
        }
        Ok(())
    }

    /// Saves changes through `storage`, writing hidden entries before the header and verifying readback.
    pub fn save_with(&mut self, storage: &mut impl MiiDbStorage) -> MiiResult<()> {
        let mut check = alloc_zeroed(DB_SIZE)?;
        let any_dirty = self.dirty.iter().any(|&b| b != 0);

        let mut handle = storage.open_rw()?;
        if let Err(err) = storage.read_at(&mut handle, 0, &mut check) {
            let _ = storage.close(handle);
            return Err(err);
        }

        if !self.writing && (mii_crc16(&check) != 0 || get_be16(&check, DB_CRC) != self.loaded_crc)
        {
            let _ = storage.close(handle);
            return Err(MiiError::Changed);
        }

        if !any_dirty && check[..] == self.file[..DB_SIZE] {
            let _ = storage.close(handle);
            self.loaded_crc = get_be16(&self.file, DB_CRC);
            self.writing = false;
            return Ok(());
        }

        self.writing = true;
        let write_res = self
            .hidden_runs(storage, &mut handle, &mut check, false)
            .and_then(|()| storage.write_at(&mut handle, 0, &self.file[..DB_SIZE]));
        let close_res = storage.close(handle);
        write_res?;
        if close_res.is_err() {
            return Err(MiiError::Io);
        }

        let mut read_handle = storage.open_read()?;
        let verify_res = (|| -> MiiResult<()> {
            storage.read_at(&mut read_handle, 0, &mut check)?;
            if check[..] != self.file[..DB_SIZE] {
                return Err(MiiError::Verify);
            }
            self.hidden_runs(storage, &mut read_handle, &mut check, true)
        })();
        let _ = storage.close(read_handle);
        verify_res?;

        self.loaded_crc = get_be16(&self.file, DB_CRC);
        self.writing = false;
        self.dirty.fill(0);
        Ok(())
    }

    /// Reads one plaza Mii from `slot` (`0..100`) without retaining the full database.
    pub fn read_slot_with(storage: &mut impl MiiDbStorage, slot: usize) -> MiiResult<Mii> {
        if slot >= MII_DB_SLOTS {
            return Err(MiiError::Arg);
        }
        let mut handle = storage.open_read()?;
        let mut head_part = match alloc_zeroed(DB_SIZE) {
            Ok(buf) => buf,
            Err(err) => {
                let _ = storage.close(handle);
                return Err(err);
            }
        };
        let read_res = storage.read_at(&mut handle, 0, &mut head_part);
        let _ = storage.close(handle);
        read_res?;

        check_header_and_crc(&head_part)?;
        let off = slot_offset(slot);
        let raw: &RawMii = head_part[off..off + MII_SIZE]
            .try_into()
            .map_err(|_| MiiError::Format)?;
        let mut id = [0u8; MII_ID_SIZE];
        id.copy_from_slice(&raw[0x18..0x20]);
        if mii_id_empty(&id) {
            return Err(MiiError::Empty);
        }
        Ok(mii_unpack(raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_slots_borrow_checked_plaza_records() {
        let mut bytes = MiiDb::new_empty_for_test().into_bytes();
        let slots = mii_visible_slots(&bytes).unwrap();
        assert_eq!(slots.len(), MII_DB_SLOTS);
        assert_eq!(slots[0].as_ptr(), bytes[4..].as_ptr());
        assert_eq!(slots[99].as_ptr(), bytes[slot_offset(99)..].as_ptr());
        assert_eq!(mii_visible_slots(&bytes[1..]), Err(MiiError::Format));
        bytes[4] ^= 1;
        assert_eq!(mii_visible_slots(&bytes), Err(MiiError::Format));
    }
}
