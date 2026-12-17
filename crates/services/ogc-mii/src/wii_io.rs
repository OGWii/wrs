//! Wii hardware I/O backends for NAND `RFL_DB.dat`, Wi-Fi MAC creation IDs,
//! and Wii Remote EEPROM storage (`#[cfg(target_arch = "powerpc")]`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use ogc_filesystem::{ISFS_OPEN_READ, ISFS_OPEN_RW, IsfsFile, initialize as isfs_init, open};
use ogc_lwp::sys::{TICKS_PER_SECOND, now_ticks, sleep_ticks};
use ogc_network::get_mac_address;
use ogc_system::time as get_time_ticks;
use wpad_sys::{
    WPAD_ERR_BAD_CHANNEL, WPAD_ERR_BADVALUE, WPAD_ERR_NO_CONTROLLER, WPAD_ERR_NONE,
    WPAD_ERR_NOT_READY, WPAD_ERR_TIMEOUT, read_eeprom, write_eeprom,
};

use crate::database::{MII_DB_FILE_SIZE, MiiDb, MiiDbStorage};
use crate::error::{MiiError, MiiResult};
use crate::record::{Mii, is_home_id, mii_id_home, mii_id_make};
use crate::remote::{
    MII_REMOTE_BLOCK, MiiRemote, RemoteTransport, read_raw_with, read_with, write_with,
};
use crate::wii_state::{CreationClock, NandBuffer, RemoteSession};

const DB_PATH: &core::ffi::CStr = c"/shared2/menu/FaceLib/RFL_DB.dat";
const SEEK_SET: i32 = 0;
const SEEK_END: i32 = 2;

const MAC_UNASKED: u8 = 0;
const MAC_KNOWN: u8 = 1;
const MAC_FAILED: u8 = 2;

static MAC_STATE: AtomicU8 = AtomicU8::new(MAC_UNASKED);
static MAC_HI: AtomicU32 = AtomicU32::new(0);
static MAC_LO: AtomicU32 = AtomicU32::new(0);
static ID_CLOCK: CreationClock = CreationClock::new();

/// NAND ISFS storage backend for `/shared2/menu/FaceLib/RFL_DB.dat`.
pub struct NandDbStorage {
    bounce: NandBuffer,
}

impl NandDbStorage {
    /// Creates a new NAND storage handle that allocates its transfer buffer on first use.
    pub const fn new() -> Self {
        Self {
            bounce: NandBuffer::new(),
        }
    }

    const fn map_nand_error(rc: i32) -> MiiError {
        match rc {
            -102 | -1 => MiiError::Denied,
            -106 => MiiError::NoFile,
            _ => MiiError::Io,
        }
    }

    fn open_mode(&mut self, mode: u8) -> MiiResult<IsfsFile> {
        let _ = isfs_init();
        let file = open(DB_PATH, mode).map_err(Self::map_nand_error)?;
        match file.seek(0, SEEK_END) {
            Ok(len) if len == MII_DB_FILE_SIZE as i32 => Ok(file),
            _ => {
                let _ = file.close();
                Err(MiiError::Format)
            }
        }
    }
}

impl Default for NandDbStorage {
    fn default() -> Self {
        Self::new()
    }
}

impl MiiDbStorage for NandDbStorage {
    type Handle = IsfsFile;

    fn open_read(&mut self) -> MiiResult<Self::Handle> {
        self.open_mode(ISFS_OPEN_READ)
    }

    fn open_rw(&mut self) -> MiiResult<Self::Handle> {
        self.open_mode(ISFS_OPEN_RW)
    }

    fn read_at(&mut self, handle: &mut Self::Handle, offset: u32, out: &mut [u8]) -> MiiResult<()> {
        let mut off = offset;
        let mut pos = 0usize;
        if out.is_empty() {
            return Ok(());
        }
        let bounce = self.bounce.get()?;
        while pos < out.len() {
            let chunk = (out.len() - pos).min(bounce.len());
            let target = i32::try_from(off).map_err(|_| MiiError::Arg)?;
            match handle.seek(target, SEEK_SET) {
                Ok(seek_pos) if seek_pos == target => {}
                _ => return Err(MiiError::Io),
            }
            match handle.read(&mut bounce[..chunk]) {
                Ok(n) if n == chunk => {}
                _ => return Err(MiiError::Io),
            }
            out[pos..pos + chunk].copy_from_slice(&bounce[..chunk]);
            pos += chunk;
            off = off.checked_add(chunk as u32).ok_or(MiiError::Arg)?;
        }
        Ok(())
    }

    fn write_at(&mut self, handle: &mut Self::Handle, offset: u32, data: &[u8]) -> MiiResult<()> {
        let mut off = offset;
        let mut pos = 0usize;
        if data.is_empty() {
            return Ok(());
        }
        let bounce = self.bounce.get()?;
        while pos < data.len() {
            let chunk = (data.len() - pos).min(bounce.len());
            bounce[..chunk].copy_from_slice(&data[pos..pos + chunk]);
            let target = i32::try_from(off).map_err(|_| MiiError::Arg)?;
            match handle.seek(target, SEEK_SET) {
                Ok(seek_pos) if seek_pos == target => {}
                _ => return Err(MiiError::Io),
            }
            match handle.write(&bounce[..chunk]) {
                Ok(n) if n == chunk => {}
                _ => return Err(MiiError::Io),
            }
            pos += chunk;
            off = off.checked_add(chunk as u32).ok_or(MiiError::Arg)?;
        }
        Ok(())
    }

    fn close(&mut self, handle: Self::Handle) -> MiiResult<()> {
        if handle.close() < 0 {
            Err(MiiError::Io)
        } else {
            Ok(())
        }
    }
}

/// Reads this Wii's Wi-Fi MAC address via IOS `/dev/net/ncd/manage`.
///
/// Waits up to 8 seconds on the first call if IOS reports `-6` right after launch.
/// Subsequent calls after a failure retry once immediately.
pub fn mii_wifi_mac() -> MiiResult<[u8; 6]> {
    let state = MAC_STATE.load(Ordering::Acquire);
    if state == MAC_KNOWN {
        let hi = MAC_HI.load(Ordering::Acquire).to_be_bytes();
        let lo = MAC_LO.load(Ordering::Acquire).to_be_bytes();
        return Ok([hi[0], hi[1], hi[2], hi[3], lo[0], lo[1]]);
    }

    let wait_secs = if state == MAC_UNASKED { 8u64 } else { 0u64 };
    let end = now_ticks().saturating_add(wait_secs.saturating_mul(TICKS_PER_SECOND));
    let mut mac = [0u8; 6];

    let mut rc = unsafe { get_mac_address(mac.as_mut_ptr().cast::<c_void>()) };
    while rc == -6 && now_ticks() < end {
        sleep_ticks((TICKS_PER_SECOND / 10).max(1));
        rc = unsafe { get_mac_address(mac.as_mut_ptr().cast::<c_void>()) };
    }

    if rc == 0 {
        let hi = u32::from_be_bytes([mac[0], mac[1], mac[2], mac[3]]);
        let lo = u32::from_be_bytes([mac[4], mac[5], 0, 0]);
        MAC_HI.store(hi, Ordering::Release);
        MAC_LO.store(lo, Ordering::Release);
        MAC_STATE.store(MAC_KNOWN, Ordering::Release);
        Ok(mac)
    } else {
        MAC_STATE.store(MAC_FAILED, Ordering::Release);
        Err(MiiError::Io)
    }
}

fn home_word() -> u32 {
    mii_wifi_mac().map(|mac| mii_id_home(&mac)).unwrap_or(0)
}

/// Assigns a fresh creation ID to `m` using this Wii's clock and Wi-Fi MAC.
///
/// Advances past the previous ID step so repeated calls within 4 seconds remain unique.
pub fn mii_make_id(m: &mut Mii) -> MiiResult<()> {
    let mac = mii_wifi_mac()?;
    let mut id = mii_id_make(get_time_ticks(), &mac);
    ID_CLOCK.reserve(&mut id);
    m.id = id;
    Ok(())
}

/// Returns `true` if `m` was created on this Wii.
pub fn mii_is_home(m: &Mii) -> bool {
    let home = home_word();
    home != 0 && is_home_id(&m.id, home)
}

/// Loads `/shared2/menu/FaceLib/RFL_DB.dat` from NAND.
pub fn mii_db_load() -> MiiResult<MiiDb> {
    let mut storage = NandDbStorage::new();
    let mut db = MiiDb::load_with(&mut storage, 0)?;
    db.set_home(home_word());
    Ok(db)
}

/// Saves modified data in `db` back to `/shared2/menu/FaceLib/RFL_DB.dat` and verifies readback.
pub fn mii_db_save(db: &mut MiiDb) -> MiiResult<()> {
    let mut storage = NandDbStorage::new();
    db.save_with(&mut storage)
}

/// Reads a single Mii from plaza `slot` (`0..100`) on NAND without keeping the full database.
pub fn mii_get(slot: usize) -> MiiResult<Mii> {
    let mut storage = NandDbStorage::new();
    MiiDb::read_slot_with(&mut storage, slot)
}

/// Wii Remote EEPROM transport backed by `wpad_sys::read_eeprom` and `wpad_sys::write_eeprom`.
/// The transport reserves its channel until dropped. Concurrent opens return
/// [`MiiError::Io`]. Direct WPAD callers must not modify these blocks concurrently.
pub struct WpadRemoteTransport {
    _session: RemoteSession,
    chan: i32,
}

impl WpadRemoteTransport {
    /// Creates a transport targeting Wii Remote channel `chan` (`0..=3`).
    pub fn new(chan: i32) -> MiiResult<Self> {
        Ok(Self {
            chan,
            _session: RemoteSession::acquire(chan)?,
        })
    }

    const fn map_wpad_error(rc: i32) -> MiiError {
        if rc == WPAD_ERR_BAD_CHANNEL as i32 || rc == WPAD_ERR_BADVALUE as i32 {
            MiiError::Arg
        } else if rc == WPAD_ERR_NO_CONTROLLER as i32 || rc == WPAD_ERR_NOT_READY as i32 {
            MiiError::NoRemote
        } else if rc == WPAD_ERR_TIMEOUT as i32 {
            MiiError::Timeout
        } else {
            MiiError::Io
        }
    }
}

impl RemoteTransport for WpadRemoteTransport {
    fn read(&mut self, addr: u32, out: &mut [u8]) -> MiiResult<()> {
        let rc = read_eeprom(self.chan, addr, out);
        if rc == WPAD_ERR_NONE as i32 {
            Ok(())
        } else {
            Err(Self::map_wpad_error(rc))
        }
    }

    fn write(&mut self, addr: u32, data: &[u8]) -> MiiResult<()> {
        let rc = write_eeprom(self.chan, addr, data);
        if rc == WPAD_ERR_NONE as i32 {
            Ok(())
        } else {
            Err(Self::map_wpad_error(rc))
        }
    }
}

/// Reads both raw EEPROM Mii blocks (`2 * MII_REMOTE_BLOCK` bytes) from Wii Remote `chan` (`0..=3`).
pub fn mii_remote_read_raw(chan: i32) -> MiiResult<[u8; 2 * MII_REMOTE_BLOCK]> {
    let mut transport = WpadRemoteTransport::new(chan)?;
    read_raw_with(&mut transport)
}

/// Reads and parses the 10 Mii slots from Wii Remote `chan` (`0..=3`).
pub fn mii_remote_read(chan: i32) -> MiiResult<MiiRemote> {
    let mut transport = WpadRemoteTransport::new(chan)?;
    read_with(&mut transport)
}

/// Writes `r` to both EEPROM copies on Wii Remote `chan` (`0..=3`) with readback verification.
pub fn mii_remote_write(chan: i32, r: &MiiRemote) -> MiiResult<()> {
    let mut transport = WpadRemoteTransport::new(chan)?;
    write_with(&mut transport, r)
}
