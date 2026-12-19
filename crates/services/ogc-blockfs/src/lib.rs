#![no_std]

//! Mount routing for block-backed filesystems.

#[cfg(not(target_arch = "powerpc"))]
compile_error!(
    "This crate targets Wii/GameCube PowerPC only. Use the powerpc-nintendo-none target."
);

extern crate alloc;

mod extent;
pub mod usb;
mod usb_route;

use alloc::string::String;
use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_void};
use core::mem::{align_of, size_of};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use ogc_filesystem_sys::DiscInterface;
use ogc_lwp_sys as lwp;

use ogc_exfat::{
    DirectoryHandle as ExfatDirectoryHandle, Error as ExfatError, FileInfo, ReadHandle, Volume,
};

/// Filesystem format selected by [`mount_sd`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    /// The existing FAT12/16/32 backend owns the mount.
    Fat,
    /// The exFAT backend owns the mount.
    Exfat,
}

/// Mount and handle lifecycle errors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// The SD device did not start or has no inserted card.
    DeviceUnavailable,
    /// The device could not read the boot records.
    Io,
    /// The exFAT boot records do not provide valid bounds.
    InvalidGeometry,
    /// The mount already exists.
    AlreadyMounted,
    /// Open files or directories still use the mount.
    Busy,
    /// No mount exists.
    NotMounted,
    /// The handle belongs to an old or different mount.
    InvalidHandle,
    /// The requested open flags are invalid.
    InvalidFlags,
    /// The file has the exFAT read-only attribute.
    PermissionDenied,
    /// The medium was removed after it was mounted.
    MediaRemoved,
    /// IOS could not query card presence. The mount is not invalidated.
    CardStatus(i32),
    /// exFAT rejected its on-disk metadata.
    Exfat(ExfatError),
    /// The mounted volume or open file does not permit writes.
    ReadOnly,
    /// The volume has no free clusters for the requested operation.
    NoSpace,
}

struct Lock<T> {
    value: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for Lock<T> {}

impl<T> Lock<T> {
    const fn new(value: T) -> Self {
        Self {
            value: UnsafeCell::new(value),
        }
    }

    fn lock(&self) -> LockGuard<'_, T> {
        let mutex = blockfs_mutex();
        if lwp::mutex_lock(mutex) != lwp::LWP_SUCCESSFUL {
            panic!("blockfs scheduler mutex lock failed");
        }
        LockGuard { lock: self, mutex }
    }
}

struct LockGuard<'a, T> {
    lock: &'a Lock<T>,
    mutex: lwp::Mutex,
}

impl<T> core::ops::Deref for LockGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: this guard holds the unique lock.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T> core::ops::DerefMut for LockGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: this guard holds the unique lock.
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T> Drop for LockGuard<'_, T> {
    fn drop(&mut self) {
        if lwp::mutex_unlock(self.mutex) != lwp::LWP_SUCCESSFUL {
            panic!("blockfs scheduler mutex unlock failed");
        }
    }
}

static MUTEX_READY: AtomicBool = AtomicBool::new(false);
static MUTEX_STARTING: AtomicBool = AtomicBool::new(false);
static mut BLOCKFS_MUTEX: lwp::Mutex = lwp::LWP_MUTEX_NULL;

fn blockfs_mutex() -> lwp::Mutex {
    if MUTEX_READY.load(Ordering::Acquire) {
        // SAFETY: the ready flag publishes the initialized mutex handle.
        return unsafe { BLOCKFS_MUTEX };
    }
    if MUTEX_STARTING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        let mut mutex = lwp::LWP_MUTEX_NULL;
        // SAFETY: `mutex` is a valid unique output reference.
        if unsafe { lwp::mutex_init(&mut mutex, 1) } != lwp::LWP_SUCCESSFUL {
            MUTEX_STARTING.store(false, Ordering::Release);
            panic!("blockfs scheduler mutex initialization failed");
        }
        // SAFETY: this thread owns initialization; READY publishes the value.
        unsafe { BLOCKFS_MUTEX = mutex };
        MUTEX_READY.store(true, Ordering::Release);
        MUTEX_STARTING.store(false, Ordering::Release);
        mutex
    } else {
        while !MUTEX_READY.load(Ordering::Acquire) {
            lwp::yield_thread();
        }
        // SAFETY: the ready flag publishes the initialized mutex handle.
        unsafe { BLOCKFS_MUTEX }
    }
}

struct ExfatMount {
    volume: Volume,
    generation: u32,
    open_handles: u32,
    started_device: bool,
    online: bool,
    read_only: bool,
    #[cfg(feature = "sd-geometry-trace")]
    capacity: Option<u64>,
    devoptab: alloc::boxed::Box<ogc_sysbase::Devoptab>,
    registered: bool,
}

// SAFETY: The Devoptab points to a static name and static callbacks. The
// registration remains in this mount and all access uses the mount lock.
unsafe impl Send for ExfatMount {}

static MOUNT: Lock<Option<ExfatMount>> = Lock::new(None);
static NEXT_GENERATION: AtomicU32 = AtomicU32::new(1);

fn ensure_online(mount: &mut ExfatMount) -> Result<(), Error> {
    if mount.online {
        // Only a successful status query reporting absence retires this mount.
        // A transient IOS error must not unregister it or invalidate its handles.
        mount.online = ogc_wiisd::card_inserted().map_err(Error::CardStatus)?;
    }
    if !mount.online {
        if mount.registered {
            if ogc_sysbase::remove_device(c"sd") < 0 {
                return Err(Error::Io);
            }
            mount.registered = false;
        }
        return Err(Error::MediaRemoved);
    }
    Ok(())
}

fn next_generation() -> u32 {
    loop {
        let generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
        if generation != 0 {
            return generation;
        }
    }
}

fn sd_transfer_error(sector: u32, writing: bool, error: ogc_wiisd::TransferFailure) -> ExfatError {
    let (command, status) = match error {
        ogc_wiisd::TransferFailure::Rejected(status) => (None, status),
        ogc_wiisd::TransferFailure::WriteProtected => return ExfatError::ReadOnly,
        ogc_wiisd::TransferFailure::Command { command, status } => (Some(command), status),
    };
    ExfatError::SdSector {
        sector,
        writing,
        command,
        status,
    }
}

// All callers own the started front SD interface under MOUNT.
fn require_sd_write_permission() -> Result<(), Error> {
    // SAFETY: MOUNT serializes the initialized front SD interface.
    unsafe { ogc_wiisd::check_write_permission() }.map_err(|error| match error {
        ogc_wiisd::TransferFailure::WriteProtected => Error::Exfat(ExfatError::ReadOnly),
        ogc_wiisd::TransferFailure::Rejected(status) => Error::CardStatus(status),
        command => Error::Exfat(sd_transfer_error(0, false, command)),
    })
}

fn stop_started_device(disc: &DiscInterface, started: bool) -> Result<(), Error> {
    if !started {
        return Ok(());
    }
    let shutdown = disc.shutdown.ok_or(Error::Io)?;
    // SAFETY: this call pairs with this mount attempt's successful startup.
    if unsafe { shutdown() } {
        Ok(())
    } else {
        Err(Error::Io)
    }
}

fn exfat_extent(disc: &'static DiscInterface, capacity: Option<u64>) -> Result<Option<u64>, Error> {
    let read = disc.read_sectors.ok_or(Error::Io)?;
    extent::exfat_extent(capacity, |lba, out| {
        // SAFETY: The output sector is aligned and holds one Wii SD sector.
        if unsafe { read(lba, 1, out.0.as_mut_ptr().cast()) } {
            Ok(())
        } else {
            Err(extent::ExtentError::Io)
        }
    })
    .map_err(|error| match error {
        extent::ExtentError::Io => Error::Io,
        extent::ExtentError::InvalidGeometry => Error::InvalidGeometry,
    })
}

/// Start Wii SD and mount either the existing FAT backend or the exFAT backend.
///
/// Legacy exFAT write mode requires a known SD capacity. For browsing or
/// unvalidated hardware use `mount_sd_exfat_read_only` instead.
pub fn mount_sd() -> Result<Format, Error> {
    mount_sd_with_policy(false, false, None)
}

/// Mount standard exFAT for browsing and launching files, without exFAT writes.
/// It never mounts the FAT backend. A caller may separately opt in to FAT.
pub fn mount_sd_exfat_read_only() -> Result<Format, Error> {
    mount_sd_with_policy(true, true, None)
}

/// Mount using a separately verified device capacity (such as an emulator's
/// private backing image) when the Wii SD driver cannot report its CSD.
///
/// # Safety
/// The supplied count must be the actual medium capacity in 512-byte sectors.
/// The same medium must remain connected until it is unmounted.
pub unsafe fn mount_sd_writable_with_capacity(sectors: u64) -> Result<Format, Error> {
    if !(24..=u64::from(u32::MAX) + 1).contains(&sectors) {
        return Err(Error::InvalidGeometry);
    }
    mount_sd_with_policy(false, false, Some(sectors))
}

/// Mount exFAT for writing only when the SD device reports its capacity.
/// It never mounts FAT or upgrades a live read-only mount.
pub fn mount_sd_exfat_writable() -> Result<Format, Error> {
    mount_sd_with_policy(false, true, None)
}

/// Mount a disposable exFAT fixture with a verified backing sector count.
/// It never mounts FAT.
///
/// # Safety
/// `sectors` must match the attached fixture's size in 512-byte sectors.
pub unsafe fn mount_sd_exfat_writable_fixture(sectors: u64) -> Result<Format, Error> {
    if !(24..=u64::from(u32::MAX) + 1).contains(&sectors) {
        return Err(Error::InvalidGeometry);
    }
    mount_sd_with_policy(false, true, Some(sectors))
}

/// Check the live exFAT SD mount's write mode and media state.
pub fn exfat_is_writable() -> Result<bool, Error> {
    let mut slot = MOUNT.lock();
    let mount = slot.as_mut().ok_or(Error::NotMounted)?;
    ensure_online(mount)?;
    if mount.read_only {
        return Ok(false);
    }
    match require_sd_write_permission() {
        Ok(()) => Ok(true),
        Err(Error::Exfat(ExfatError::ReadOnly)) => Ok(false),
        Err(error) => Err(error),
    }
}

fn mount_sd_with_policy(
    read_only: bool,
    exfat_only: bool,
    verified_capacity: Option<u64>,
) -> Result<Format, Error> {
    let mut mount_slot = MOUNT.lock();
    if let Some(mount) = mount_slot.as_mut() {
        ensure_online(mount)?;
        if mount.read_only != read_only {
            return Err(Error::Busy);
        }
        if !mount.registered {
            // SAFETY: the boxed Devoptab remains alive in `MOUNT`.
            if unsafe { ogc_sysbase::add_device(&*mount.devoptab) } < 0 {
                return Err(Error::Io);
            }
            mount.registered = true;
        }
        return Ok(Format::Exfat);
    }
    if ogc_fat::is_mounted(c"sd") {
        return if exfat_only {
            Err(Error::AlreadyMounted)
        } else {
            Ok(Format::Fat)
        };
    }

    // A removed FAT mount or failed shutdown still owns SD. Let the
    // caller close its handles and retry unmount before probing a new card.
    if ogc_fat::media_generation(c"sd").is_some() {
        return Err(Error::Busy);
    }

    let disc = &ogc_wiisd::WII_SD_INTERFACE;
    // SAFETY: MOUNT serializes SD access. No FAT mount owns the transport.
    let started_device =
        unsafe { ogc_wiisd::startup_with_card() }.map_err(|error| match error {
            ogc_wiisd::StartupError::Unavailable => Error::DeviceUnavailable,
            ogc_wiisd::StartupError::CardStatus(status) => Error::CardStatus(status),
            ogc_wiisd::StartupError::Shutdown => Error::Io,
        })?;

    let capacity = ogc_wiisd::sector_count().or(verified_capacity);
    let mounted = if let Some(sectors) = capacity.filter(|_| read_only) {
        // SAFETY: Wii SD startup succeeded and the CSD supplies the capacity.
        unsafe { Volume::mount(disc, sectors, 512) }
            .map(Some)
            .or_else(|err| {
                if err == ExfatError::NotFound {
                    Ok(None)
                } else {
                    Err(Error::Exfat(err))
                }
            })
    } else {
        (|| match exfat_extent(disc, capacity)? {
            None => Ok(None),
            Some(extent) => {
                if read_only {
                    // The recognized boot/partition extent bounds these reads.
                    // Unknown capacity never authorizes writes.
                    unsafe { Volume::mount(disc, extent, 512) }
                        .map(Some)
                        .map_err(Error::Exfat)
                } else {
                    require_sd_write_permission()?;
                    let count = capacity.ok_or(Error::InvalidGeometry)?;
                    Volume::mount_writable_with_io(
                        count,
                        512,
                        |sector, out| {
                            let out = out.try_into().map_err(|_| ExfatError::Io)?;
                            // SAFETY: Wii SD is started and access is serialized by MOUNT.
                            unsafe { ogc_wiisd::read_sector_checked(sector, out) }
                                .map_err(|error| sd_transfer_error(sector, false, error))
                        },
                        |sector, input| {
                            let input = input.try_into().map_err(|_| ExfatError::Io)?;
                            // SAFETY: Wii SD is started and access is serialized by MOUNT.
                            unsafe { ogc_wiisd::write_sector_checked(sector, input) }
                                .map_err(|error| sd_transfer_error(sector, true, error))
                        },
                    )
                    .map(Some)
                    .map_err(Error::Exfat)
                }
            }
        })()
    };
    let volume = match mounted {
        Ok(Some(volume)) => volume,
        Ok(None) => {
            stop_started_device(disc, started_device)?;
            if exfat_only {
                return Err(Error::Exfat(ExfatError::NotFound));
            }
            drop(mount_slot);
            ogc_fat::mount_sd().map_err(|_| Error::Io)?;
            return Ok(Format::Fat);
        }
        Err(error) => {
            stop_started_device(disc, started_device)?;
            return Err(error);
        }
    };
    *mount_slot = Some(ExfatMount {
        volume,
        generation: next_generation(),
        open_handles: 0,
        started_device,
        online: true,
        read_only,
        #[cfg(feature = "sd-geometry-trace")]
        capacity,
        devoptab: make_devoptab(),
        registered: false,
    });
    let mount = mount_slot.as_mut().expect("mount was inserted");
    // SAFETY: the boxed Devoptab remains alive until RemoveDevice succeeds.
    if unsafe { ogc_sysbase::add_device(&*mount.devoptab) } < 0 {
        let failed = mount_slot.take().expect("mount was inserted");
        drop(mount_slot);
        stop_started_device(disc, failed.started_device)?;
        return Err(Error::Io);
    }
    mount.registered = true;
    Ok(Format::Exfat)
}

/// Diagnostic view of the mounted SD card. This makes no sector writes.
#[cfg(feature = "sd-geometry-trace")]
#[derive(Debug)]
pub struct SdGeometryTrace {
    pub csd: Option<[u8; 16]>,
    pub capacity_sectors: Option<u64>,
    pub extent_end: Result<Option<u64>, Error>,
}

#[cfg(feature = "sd-geometry-trace")]
pub fn trace_exfat_sd_geometry() -> Result<SdGeometryTrace, Error> {
    let mut slot = MOUNT.lock();
    let mount = slot.as_mut().ok_or(Error::NotMounted)?;
    ensure_online(mount)?;
    Ok(SdGeometryTrace {
        csd: ogc_wiisd::trace_csd(),
        capacity_sectors: ogc_wiisd::sector_count(),
        extent_end: exfat_extent(&ogc_wiisd::WII_SD_INTERFACE, mount.capacity),
    })
}

/// Return whether blockfs owns this SD mount, including a removed medium.
pub fn exfat_is_mounted() -> bool {
    MOUNT.lock().is_some()
}

/// Read the cached exFAT state without waiting for the storage worker.
/// No mount can exist before the first mutex initialization.
pub fn try_exfat_is_online() -> Option<bool> {
    if !MUTEX_READY.load(Ordering::Acquire) {
        return Some(false);
    }
    let mutex = blockfs_mutex();
    if lwp::mutex_try_lock(mutex) != lwp::LWP_SUCCESSFUL {
        return None;
    }
    let slot = LockGuard {
        lock: &MOUNT,
        mutex,
    };
    Some(
        slot.as_ref()
            .is_some_and(|mount| mount.online && mount.registered),
    )
}

/// Cached state, without calling IOS on the UI thread.
pub fn exfat_is_online() -> bool {
    MOUNT
        .lock()
        .as_ref()
        .is_some_and(|mount| mount.online && mount.registered)
}

/// Recheck an owned SD mount on a storage worker. Do not start or stop SD
/// from a competing FAT presence probe while blockfs owns the transport.
pub fn probe_exfat_sd() -> Result<bool, Error> {
    let mut slot = MOUNT.lock();
    let mount = slot.as_mut().ok_or(Error::NotMounted)?;
    match ensure_online(mount) {
        Ok(()) => Ok(true),
        Err(Error::MediaRemoved) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Unmount SD after all file and directory handles have closed.
pub fn unmount_sd() -> Result<(), Error> {
    let mut slot = MOUNT.lock();
    let Some(mounted) = slot.as_ref() else {
        // A FAT owner can outlive its devoptab entry. Use its guarded
        // teardown even if the media monitor already hid the mount.
        return ogc_fat::unmount(c"sd").map_err(|error| match error {
            ogc_fat::FatError::NotFound => Error::NotMounted,
            ogc_fat::FatError::Busy => Error::Busy,
            _ => Error::Io,
        });
    };
    if mounted.open_handles != 0 {
        return Err(Error::Busy);
    }
    if mounted.registered && ogc_sysbase::remove_device(c"sd") < 0 {
        return Err(Error::Io);
    }
    if let Some(mounted) = slot.as_mut() {
        mounted.registered = false;
    }
    let mount = slot.take().ok_or(Error::NotMounted)?;
    if mount.started_device
        && let Some(shutdown) = ogc_wiisd::WII_SD_INTERFACE.shutdown
        && !unsafe { shutdown() }
    {
        let mut mount = mount;
        // SAFETY: the boxed Devoptab remains alive in this mount.
        if unsafe { ogc_sysbase::add_device(&*mount.devoptab) } >= 0 {
            mount.registered = true;
        }
        *slot = Some(mount);
        return Err(Error::Io);
    }
    Ok(())
}

/// Return metadata from the mounted exFAT volume.
pub fn stat(path: &str) -> Result<FileInfo, Error> {
    let mut slot = MOUNT.lock();
    let mount = slot.as_mut().ok_or(Error::NotMounted)?;
    ensure_online(mount)?;
    mount.volume.stat(path).map_err(Error::Exfat)
}

/// Remove a directory tree while no file or directory cursor is outstanding.
pub fn remove_directory_tree(path: &str) -> Result<(), Error> {
    let mut slot = MOUNT.lock();
    let mount = slot.as_mut().ok_or(Error::NotMounted)?;
    ensure_online(mount)?;
    if mount.read_only {
        return Err(Error::ReadOnly);
    }
    if mount.open_handles != 0 {
        return Err(Error::Busy);
    }
    mount
        .volume
        .remove_directory_tree(path)
        .map_err(Error::Exfat)
}

/// Open an exFAT file for reading.
pub fn open(path: &str) -> Result<File, Error> {
    open_with_flags(path, ogc_sysbase::O_RDONLY)
}

/// Open an exFAT file for writing. Writes can grow the file and allocate clusters.
pub fn open_write(path: &str) -> Result<File, Error> {
    open_with_flags(path, ogc_sysbase::O_WRONLY)
}

/// Open a file and append each write at its current end.
pub fn open_append(path: &str) -> Result<File, Error> {
    open_with_flags(path, ogc_sysbase::O_WRONLY | ogc_sysbase::O_APPEND)
}

/// Create an empty exFAT file and open it for reading and writing.
pub fn create_file(path: &str) -> Result<File, Error> {
    open_with_flags(
        path,
        ogc_sysbase::O_RDWR | ogc_sysbase::O_CREAT | ogc_sysbase::O_EXCL,
    )
}

/// Create a new file exclusively, write the entire payload, and check the
/// medium after writing. Existing files are never replaced. An error may
/// leave an incomplete file; flushing is not a power-loss durability barrier.
pub fn write_new_file(path: &str, bytes: &[u8]) -> Result<(), Error> {
    let mut file = create_file(path)?;
    if !bytes.is_empty() && file.write(bytes)? != bytes.len() {
        return Err(Error::Io);
    }
    file.flush()
}

/// Open an exFAT file with Newlib access and creation flags.
pub fn open_with_flags(path: &str, flags: i32) -> Result<File, Error> {
    use ogc_sysbase::{O_ACCMODE, O_APPEND, O_CREAT, O_EXCL, O_RDONLY, O_RDWR, O_TRUNC, O_WRONLY};

    let access = flags & O_ACCMODE;
    let readable = matches!(access, O_RDONLY | O_RDWR);
    let writable = matches!(access, O_WRONLY | O_RDWR);
    let create = flags & O_CREAT != 0;
    let exclusive = flags & O_EXCL != 0;
    let truncate = flags & O_TRUNC != 0;
    let append = flags & O_APPEND != 0;
    if flags & !(O_ACCMODE | O_CREAT | O_EXCL | O_TRUNC | O_APPEND) != 0
        || !(readable || writable)
        || (!writable && (create || truncate || append))
        || (exclusive && !create)
    {
        return Err(Error::InvalidFlags);
    }

    let mut slot = MOUNT.lock();
    let mount = slot.as_mut().ok_or(Error::NotMounted)?;
    ensure_online(mount)?;
    if mount.read_only && writable {
        return Err(Error::ReadOnly);
    }
    let next_handles = mount.open_handles.checked_add(1).ok_or(Error::Busy)?;
    let mut handle = if exclusive {
        mount.volume.create_file(path)
    } else {
        match mount.volume.open_handle(path) {
            Err(ExfatError::NotFound) if create => mount.volume.create_file(path),
            result => result,
        }
    }
    .map_err(Error::Exfat)?;
    if writable && handle.is_readonly() {
        return Err(Error::PermissionDenied);
    }
    if truncate {
        mount
            .volume
            .truncate_handle(&mut handle, 0)
            .map_err(Error::Exfat)?;
    }
    let position = if append {
        let length = mount.volume.handle_len(&mut handle).map_err(Error::Exfat)?;
        mount
            .volume
            .seek_handle(&mut handle, length)
            .map_err(Error::Exfat)?;
        length
    } else {
        0
    };
    mount.open_handles = next_handles;
    Ok(File {
        generation: mount.generation,
        handle: Some(handle),
        position,
        readable,
        writable,
        append,
    })
}

/// Open an exFAT directory. Dropping the handle releases one mount reference.
pub fn open_dir(path: &str) -> Result<Directory, Error> {
    let mut slot = MOUNT.lock();
    let mount = slot.as_mut().ok_or(Error::NotMounted)?;
    ensure_online(mount)?;
    let handle = mount.volume.open_dir_handle(path).map_err(Error::Exfat)?;
    mount.open_handles = mount.open_handles.checked_add(1).ok_or(Error::Busy)?;
    Ok(Directory {
        generation: mount.generation,
        handle: Some(handle),
    })
}

fn release(generation: u32) {
    if let Some(mount) = MOUNT.lock().as_mut()
        && mount.generation == generation
    {
        mount.open_handles = mount.open_handles.saturating_sub(1);
    }
}

/// An open exFAT file.
pub struct File {
    generation: u32,
    handle: Option<ReadHandle>,
    position: u64,
    readable: bool,
    writable: bool,
    append: bool,
}

impl File {
    /// Return the file size in bytes.
    pub fn len(&mut self) -> Result<u64, Error> {
        self.metadata().map(|(size, _)| size)
    }

    /// Check whether the file has zero bytes.
    pub fn is_empty(&mut self) -> Result<bool, Error> {
        self.len().map(|size| size == 0)
    }

    /// Return the current file size and read-only attribute.
    pub fn metadata(&mut self) -> Result<(u64, bool), Error> {
        let mut slot = MOUNT.lock();
        let mount = slot.as_mut().ok_or(Error::MediaRemoved)?;
        if mount.generation != self.generation {
            return Err(Error::InvalidHandle);
        }
        ensure_online(mount)?;
        let handle = self.handle.as_mut().ok_or(Error::InvalidHandle)?;
        let size = mount.volume.handle_len(handle).map_err(Error::Exfat)?;
        Ok((size, handle.is_readonly()))
    }

    /// Return the current file offset.
    pub fn position(&self) -> u64 {
        self.position
    }

    /// Seek to an absolute byte offset.
    pub fn seek(&mut self, position: u64) -> Result<(), Error> {
        let mut slot = MOUNT.lock();
        let mount = slot.as_mut().ok_or(Error::MediaRemoved)?;
        if mount.generation != self.generation {
            return Err(Error::InvalidHandle);
        }
        ensure_online(mount)?;
        mount
            .volume
            .seek_handle(self.handle.as_mut().ok_or(Error::InvalidHandle)?, position)
            .map_err(Error::Exfat)?;
        self.position = position;
        Ok(())
    }

    /// Read from the current byte offset.
    pub fn read(&mut self, out: &mut [u8]) -> Result<usize, Error> {
        if !self.readable {
            return Err(Error::InvalidHandle);
        }
        let mut slot = MOUNT.lock();
        let mount = slot.as_mut().ok_or(Error::MediaRemoved)?;
        if mount.generation != self.generation {
            return Err(Error::InvalidHandle);
        }
        ensure_online(mount)?;
        let count = mount
            .volume
            .read_handle(self.handle.as_mut().ok_or(Error::InvalidHandle)?, out)
            .map_err(Error::Exfat)?;
        self.position = self
            .position
            .checked_add(count as u64)
            .ok_or(Error::InvalidHandle)?;
        Ok(count)
    }

    /// Write bytes at the current offset, growing the file when required.
    pub fn write(&mut self, input: &[u8]) -> Result<usize, Error> {
        if !self.writable {
            return Err(Error::InvalidHandle);
        }
        let mut slot = MOUNT.lock();
        let mount = slot.as_mut().ok_or(Error::MediaRemoved)?;
        if mount.generation != self.generation {
            return Err(Error::InvalidHandle);
        }
        ensure_online(mount)?;
        let handle = self.handle.as_mut().ok_or(Error::InvalidHandle)?;
        if self.append {
            let end = mount.volume.handle_len(handle).map_err(Error::Exfat)?;
            mount
                .volume
                .seek_handle(handle, end)
                .map_err(Error::Exfat)?;
            self.position = end;
        }
        let count = mount
            .volume
            .write_handle(handle, input)
            .map_err(Error::Exfat)?;
        self.position = self
            .position
            .checked_add(count as u64)
            .ok_or(Error::InvalidHandle)?;
        Ok(count)
    }

    /// Set the file length and return errors from allocation and metadata writes.
    pub fn truncate(&mut self, length: u64) -> Result<(), Error> {
        if !self.writable {
            return Err(Error::InvalidHandle);
        }
        let mut slot = MOUNT.lock();
        let mount = slot.as_mut().ok_or(Error::MediaRemoved)?;
        if mount.generation != self.generation {
            return Err(Error::InvalidHandle);
        }
        ensure_online(mount)?;
        mount
            .volume
            .truncate_handle(self.handle.as_mut().ok_or(Error::InvalidHandle)?, length)
            .map_err(Error::Exfat)
    }

    /// Check that the medium remains online after synchronous sector writes.
    pub fn flush(&mut self) -> Result<(), Error> {
        let mut slot = MOUNT.lock();
        let mount = slot.as_mut().ok_or(Error::MediaRemoved)?;
        if mount.generation != self.generation {
            return Err(Error::InvalidHandle);
        }
        ensure_online(mount)?;
        mount
            .volume
            .sync_handle(self.handle.as_ref().ok_or(Error::InvalidHandle)?)
            .map_err(Error::Exfat)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        self.handle.take();
        release(self.generation);
    }
}

/// An open read-only exFAT directory.
pub struct Directory {
    generation: u32,
    handle: Option<ExfatDirectoryHandle>,
}

impl Directory {
    /// Return the next entry or `None` at end of directory.
    pub fn next_entry(&mut self) -> Result<Option<FileInfo>, Error> {
        let mut slot = MOUNT.lock();
        let mount = slot.as_mut().ok_or(Error::MediaRemoved)?;
        if mount.generation != self.generation {
            return Err(Error::InvalidHandle);
        }
        ensure_online(mount)?;
        mount
            .volume
            .next_dir_handle(self.handle.as_mut().ok_or(Error::InvalidHandle)?)
            .map_err(Error::Exfat)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        self.handle.take();
        release(self.generation);
    }
}

/// Map a mount error to a Newlib errno value.
pub fn errno(error: &Error) -> i32 {
    match error {
        Error::DeviceUnavailable | Error::MediaRemoved => ogc_sysbase::ENODEV,
        Error::Io | Error::CardStatus(_) => ogc_sysbase::EIO,
        Error::InvalidGeometry | Error::Exfat(ExfatError::InvalidBoot) => ogc_sysbase::EBADMSG,
        Error::AlreadyMounted | Error::Busy => ogc_sysbase::EBUSY,
        Error::NotMounted => ogc_sysbase::ENODEV,
        Error::InvalidFlags => ogc_sysbase::EINVAL,
        Error::PermissionDenied => ogc_sysbase::EACCES,
        Error::InvalidHandle => ogc_sysbase::EBADF,
        Error::Exfat(ExfatError::NotFound) => ogc_sysbase::ENOENT,
        Error::Exfat(ExfatError::Io | ExfatError::SdSector { .. }) => ogc_sysbase::EIO,
        Error::Exfat(ExfatError::InvalidHandle) => ogc_sysbase::EBADF,
        Error::Exfat(ExfatError::NotDirectory) => ogc_sysbase::ENOTDIR,
        Error::Exfat(ExfatError::IsDirectory) => ogc_sysbase::EISDIR,
        Error::Exfat(ExfatError::InvalidPath) => ogc_sysbase::EINVAL,
        Error::Exfat(ExfatError::Unsupported | ExfatError::Corrupt) => ogc_sysbase::EIO,
        Error::ReadOnly | Error::Exfat(ExfatError::ReadOnly) => ogc_sysbase::EROFS,
        Error::NoSpace | Error::Exfat(ExfatError::NoSpace) => ogc_sysbase::ENOSPC,
        Error::Exfat(ExfatError::Dirty) => ogc_sysbase::EIO,
        Error::Exfat(ExfatError::AlreadyExists) => ogc_sysbase::EEXIST,
    }
}

const FILE_MAGIC: u32 = 0x4246_5331;
const DIR_MAGIC: u32 = 0x4244_5331;

struct FileState {
    magic: u32,
    file: Option<File>,
}

struct DirState {
    magic: u32,
    directory: Option<Directory>,
}

fn make_devoptab() -> alloc::boxed::Box<ogc_sysbase::Devoptab> {
    alloc::boxed::Box::new(ogc_sysbase::Devoptab {
        name: c"sd".as_ptr(),
        struct_size: size_of::<FileState>(),
        open_r: Some(open_r),
        close_r: Some(close_r),
        write_r: Some(write_r),
        read_r: Some(read_r),
        seek_r: Some(seek_r),
        fstat_r: Some(fstat_r),
        stat_r: Some(stat_r),
        link_r: None,
        unlink_r: None,
        chdir_r: None,
        rename_r: None,
        mkdir_r: None,
        dir_state_size: size_of::<DirState>(),
        diropen_r: Some(diropen_r),
        dirreset_r: None,
        dirnext_r: Some(dirnext_r),
        dirclose_r: Some(dirclose_r),
        statvfs_r: None,
        ftruncate_r: Some(ftruncate_r),
        fsync_r: Some(fsync_r),
        device_data: null_mut(),
        chmod_r: None,
        fchmod_r: None,
        rmdir_r: None,
        lstat_r: Some(stat_r),
        utimes_r: None,
        fpathconf_r: None,
        pathconf_r: None,
        symlink_r: None,
        readlink_r: None,
    })
}

fn set_errno(r: *mut ogc_sysbase::Reent, value: i32) {
    // SAFETY: Newlib passes its writable per-thread reent structure.
    unsafe { ogc_sysbase::set_reent_errno(r, value) };
}

unsafe fn path_str<'a>(path: *const c_char) -> Result<&'a str, i32> {
    if path.is_null() {
        return Err(ogc_sysbase::EINVAL);
    }
    // SAFETY: Devoptab passes a NUL-terminated path for the callback duration.
    unsafe { CStr::from_ptr(path) }
        .to_str()
        .map_err(|_| ogc_sysbase::EINVAL)
}

fn relative_path(path: &str) -> &str {
    path.strip_prefix("sd:").unwrap_or(path)
}

unsafe fn file_state<'a>(ptr: *mut c_void) -> Result<&'a mut FileState, i32> {
    if ptr.is_null() || !(ptr as usize).is_multiple_of(align_of::<FileState>()) {
        return Err(ogc_sysbase::EBADF);
    }
    // SAFETY: Newlib allocated `struct_size` bytes for this Devoptab handle.
    let state = unsafe { &mut *ptr.cast::<FileState>() };
    if state.magic != FILE_MAGIC || state.file.is_none() {
        return Err(ogc_sysbase::EBADF);
    }
    Ok(state)
}

unsafe fn dir_state<'a>(iter: *mut ogc_sysbase::DirIter) -> Result<&'a mut DirState, i32> {
    if iter.is_null() || !iter.is_aligned() {
        return Err(ogc_sysbase::EBADF);
    }
    // SAFETY: Newlib provides a DirIter and storage sized by dir_state_size.
    let ptr = unsafe { (*iter).dir_struct };
    if ptr.is_null() || !(ptr as usize).is_multiple_of(align_of::<DirState>()) {
        return Err(ogc_sysbase::EBADF);
    }
    let state = unsafe { &mut *ptr.cast::<DirState>() };
    if state.magic != DIR_MAGIC || state.directory.is_none() {
        return Err(ogc_sysbase::EBADF);
    }
    Ok(state)
}

unsafe extern "C" fn open_r(
    r: *mut ogc_sysbase::Reent,
    ptr: *mut c_void,
    path: *const c_char,
    flags: i32,
    _mode: i32,
) -> i32 {
    let path = match unsafe { path_str(path) } {
        Ok(path) => path,
        Err(errno) => {
            set_errno(r, errno);
            return -1;
        }
    };
    if ptr.is_null() || !(ptr as usize).is_multiple_of(align_of::<FileState>()) {
        set_errno(r, ogc_sysbase::EBADF);
        return -1;
    }
    match open_with_flags(relative_path(path), flags) {
        Ok(file) => {
            // SAFETY: Newlib provided uninitialized storage of `struct_size`.
            unsafe {
                ptr.cast::<FileState>().write(FileState {
                    magic: FILE_MAGIC,
                    file: Some(file),
                })
            };
            0
        }
        Err(error) => {
            set_errno(r, errno(&error));
            -1
        }
    }
}

unsafe extern "C" fn ftruncate_r(r: *mut ogc_sysbase::Reent, ptr: *mut c_void, length: i64) -> i32 {
    if length < 0 {
        set_errno(r, ogc_sysbase::EINVAL);
        return -1;
    }
    let state = match unsafe { file_state(ptr) } {
        Ok(state) => state,
        Err(errno) => {
            set_errno(r, errno);
            return -1;
        }
    };
    match state
        .file
        .as_mut()
        .expect("validated file state")
        .truncate(length as u64)
    {
        Ok(()) => 0,
        Err(error) => {
            set_errno(r, errno(&error));
            -1
        }
    }
}

unsafe extern "C" fn fsync_r(r: *mut ogc_sysbase::Reent, ptr: *mut c_void) -> i32 {
    let state = match unsafe { file_state(ptr) } {
        Ok(state) => state,
        Err(errno) => {
            set_errno(r, errno);
            return -1;
        }
    };
    match state.file.as_mut().expect("validated file state").flush() {
        Ok(()) => 0,
        Err(error) => {
            set_errno(r, errno(&error));
            -1
        }
    }
}

unsafe extern "C" fn close_r(r: *mut ogc_sysbase::Reent, ptr: *mut c_void) -> i32 {
    match unsafe { file_state(ptr) } {
        Ok(state) => {
            state.magic = 0;
            let mut file = state.file.take().expect("validated file state");
            let flushed = file.flush();
            drop(file);
            match flushed {
                Ok(()) => 0,
                Err(error) => {
                    set_errno(r, errno(&error));
                    -1
                }
            }
        }
        Err(errno) => {
            set_errno(r, errno);
            -1
        }
    }
}

unsafe extern "C" fn read_r(
    r: *mut ogc_sysbase::Reent,
    ptr: *mut c_void,
    out: *mut c_char,
    length: usize,
) -> isize {
    if length > isize::MAX as usize || (length != 0 && out.is_null()) {
        set_errno(r, ogc_sysbase::EINVAL);
        return -1;
    }
    let state = match unsafe { file_state(ptr) } {
        Ok(state) => state,
        Err(errno) => {
            set_errno(r, errno);
            return -1;
        }
    };
    let data = if length == 0 {
        core::ptr::NonNull::<u8>::dangling().as_ptr()
    } else {
        out.cast::<u8>()
    };
    // SAFETY: Newlib provides a writable buffer with the requested length.
    let buffer = unsafe { core::slice::from_raw_parts_mut(data, length) };
    match state
        .file
        .as_mut()
        .expect("validated file state")
        .read(buffer)
    {
        Ok(count) => count as isize,
        Err(error) => {
            set_errno(r, errno(&error));
            -1
        }
    }
}

unsafe extern "C" fn write_r(
    r: *mut ogc_sysbase::Reent,
    ptr: *mut c_void,
    data: *const c_char,
    length: usize,
) -> isize {
    if length > isize::MAX as usize || (length != 0 && data.is_null()) {
        set_errno(r, ogc_sysbase::EINVAL);
        return -1;
    }
    let state = match unsafe { file_state(ptr) } {
        Ok(state) => state,
        Err(errno) => {
            set_errno(r, errno);
            return -1;
        }
    };
    let input_ptr = if length == 0 {
        core::ptr::NonNull::<u8>::dangling().as_ptr()
    } else {
        data.cast::<u8>()
    };
    // SAFETY: Newlib provides a readable buffer with the requested length.
    let input = unsafe { core::slice::from_raw_parts(input_ptr, length) };
    match state
        .file
        .as_mut()
        .expect("validated file state")
        .write(input)
    {
        Ok(count) => count as isize,
        Err(error) => {
            set_errno(r, errno(&error));
            -1
        }
    }
}

unsafe extern "C" fn seek_r(
    r: *mut ogc_sysbase::Reent,
    ptr: *mut c_void,
    offset: i64,
    whence: i32,
) -> i64 {
    let state = match unsafe { file_state(ptr) } {
        Ok(state) => state,
        Err(errno) => {
            set_errno(r, errno);
            return -1;
        }
    };
    let file = state.file.as_mut().expect("validated file state");
    let base = match whence {
        ogc_sysbase::SEEK_SET => 0,
        ogc_sysbase::SEEK_CUR => file.position(),
        ogc_sysbase::SEEK_END => match file.len() {
            Ok(length) => length,
            Err(error) => {
                set_errno(r, errno(&error));
                return -1;
            }
        },
        _ => {
            set_errno(r, ogc_sysbase::EINVAL);
            return -1;
        }
    };
    let target = i128::from(base) + i128::from(offset);
    if target < 0 || target > i128::from(i64::MAX) {
        set_errno(r, ogc_sysbase::EINVAL);
        return -1;
    }
    let target = target as u64;
    match file.seek(target) {
        Ok(()) => target as i64,
        Err(error) => {
            set_errno(r, errno(&error));
            -1
        }
    }
}

fn fill_stat(stat: &mut ogc_sysbase::Stat, info: &FileInfo) -> Result<(), i32> {
    stat.st_size = i64::try_from(info.size).map_err(|_| ogc_sysbase::EOVERFLOW)?;
    stat.st_mode = if info.is_dir {
        0o040555
    } else if info.readonly {
        0o100444
    } else {
        0o100666
    };
    stat.st_nlink = 1;
    stat.st_blksize = 512;
    stat.st_blocks = i32::try_from(info.size.div_ceil(512)).unwrap_or(i32::MAX);
    Ok(())
}

unsafe extern "C" fn fstat_r(
    r: *mut ogc_sysbase::Reent,
    ptr: *mut c_void,
    out: *mut c_void,
) -> i32 {
    if out.is_null() || !(out as usize).is_multiple_of(align_of::<ogc_sysbase::Stat>()) {
        set_errno(r, ogc_sysbase::EINVAL);
        return -1;
    }
    let state = match unsafe { file_state(ptr) } {
        Ok(state) => state,
        Err(errno) => {
            set_errno(r, errno);
            return -1;
        }
    };
    let file = state.file.as_mut().expect("validated file state");
    let info = match file.metadata() {
        Ok((size, readonly)) => FileInfo {
            name: String::new(),
            size,
            is_dir: false,
            readonly,
        },
        Err(error) => {
            set_errno(r, errno(&error));
            return -1;
        }
    };
    let stat = unsafe { &mut *out.cast::<ogc_sysbase::Stat>() };
    *stat = ogc_sysbase::Stat::default();
    match fill_stat(stat, &info) {
        Ok(()) => 0,
        Err(errno) => {
            set_errno(r, errno);
            -1
        }
    }
}

unsafe extern "C" fn stat_r(
    r: *mut ogc_sysbase::Reent,
    path: *const c_char,
    out: *mut c_void,
) -> i32 {
    if out.is_null() || !(out as usize).is_multiple_of(align_of::<ogc_sysbase::Stat>()) {
        set_errno(r, ogc_sysbase::EINVAL);
        return -1;
    }
    let path = match unsafe { path_str(path) } {
        Ok(path) => path,
        Err(errno) => {
            set_errno(r, errno);
            return -1;
        }
    };
    let info = match stat(relative_path(path)) {
        Ok(info) => info,
        Err(error) => {
            set_errno(r, errno(&error));
            return -1;
        }
    };
    let stat = unsafe { &mut *out.cast::<ogc_sysbase::Stat>() };
    *stat = ogc_sysbase::Stat::default();
    match fill_stat(stat, &info) {
        Ok(()) => 0,
        Err(errno) => {
            set_errno(r, errno);
            -1
        }
    }
}

unsafe extern "C" fn diropen_r(
    r: *mut ogc_sysbase::Reent,
    iter: *mut ogc_sysbase::DirIter,
    path: *const c_char,
) -> *mut ogc_sysbase::DirIter {
    if iter.is_null() || !iter.is_aligned() {
        set_errno(r, ogc_sysbase::EINVAL);
        return null_mut();
    }
    let dir_struct = unsafe { (*iter).dir_struct };
    if dir_struct.is_null() || !(dir_struct as usize).is_multiple_of(align_of::<DirState>()) {
        set_errno(r, ogc_sysbase::EBADF);
        return null_mut();
    }
    let path = match unsafe { path_str(path) } {
        Ok(path) => path,
        Err(errno) => {
            set_errno(r, errno);
            return null_mut();
        }
    };
    match open_dir(relative_path(path)) {
        Ok(directory) => {
            unsafe {
                dir_struct.cast::<DirState>().write(DirState {
                    magic: DIR_MAGIC,
                    directory: Some(directory),
                })
            };
            iter
        }
        Err(error) => {
            set_errno(r, errno(&error));
            null_mut()
        }
    }
}

unsafe extern "C" fn dirnext_r(
    r: *mut ogc_sysbase::Reent,
    iter: *mut ogc_sysbase::DirIter,
    filename: *mut c_char,
    out: *mut c_void,
) -> i32 {
    if filename.is_null() {
        set_errno(r, ogc_sysbase::EINVAL);
        return -1;
    }
    let state = match unsafe { dir_state(iter) } {
        Ok(state) => state,
        Err(errno) => {
            set_errno(r, errno);
            return -1;
        }
    };
    let next = match state
        .directory
        .as_mut()
        .expect("validated directory state")
        .next_entry()
    {
        Ok(Some(entry)) => entry,
        Ok(None) => return -1,
        Err(error) => {
            set_errno(r, errno(&error));
            return -1;
        }
    };
    if next.name.len() > 255 {
        set_errno(r, ogc_sysbase::EOVERFLOW);
        return -1;
    }
    unsafe {
        core::ptr::copy_nonoverlapping(next.name.as_ptr(), filename.cast::<u8>(), next.name.len());
        *filename.cast::<u8>().add(next.name.len()) = 0;
    }
    if !out.is_null() && (out as usize).is_multiple_of(align_of::<ogc_sysbase::Stat>()) {
        let stat = unsafe { &mut *out.cast::<ogc_sysbase::Stat>() };
        *stat = ogc_sysbase::Stat::default();
        if let Err(errno) = fill_stat(stat, &next) {
            set_errno(r, errno);
            return -1;
        }
    }
    0
}

unsafe extern "C" fn dirclose_r(
    r: *mut ogc_sysbase::Reent,
    iter: *mut ogc_sysbase::DirIter,
) -> i32 {
    match unsafe { dir_state(iter) } {
        Ok(state) => {
            state.magic = 0;
            drop(state.directory.take());
            0
        }
        Err(errno) => {
            set_errno(r, errno);
            -1
        }
    }
}
