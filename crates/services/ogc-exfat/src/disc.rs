//! exFAT access through the existing console block device ABI.

use alloc::{boxed::Box, string::String};
use core::sync::atomic::{AtomicU32, Ordering};
#[cfg(target_arch = "powerpc")]
use ogc_filesystem_sys::DiscInterface;

use crate::{
    Error,
    reader::{
        directory::Entry,
        mount::{Directory, Mounted},
        stream::{Cursor, WriteSector},
    },
};

type ReadSector = Box<dyn FnMut(u64, &mut [u8]) -> Result<(), Error> + Send>;
// 4 KiB bounded DMA bounce buffer: eight 512-byte Wii SD sectors.
const READ_BYTES: usize = 4096;

/// An exFAT volume. The caller manages device startup and shutdown.
pub struct Volume {
    mounted: Mounted<ReadSector, WriteSector>,
    identity: u32,
}

static NEXT_VOLUME_ID: AtomicU32 = AtomicU32::new(1);

fn next_volume_id() -> u32 {
    loop {
        let identity = NEXT_VOLUME_ID.fetch_add(1, Ordering::Relaxed);
        if identity != 0 {
            return identity;
        }
    }
}

/// The stored name, length in bytes, and type of a directory entry.
#[derive(Debug, Eq, PartialEq)]
pub struct FileInfo {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    /// The file has the exFAT read-only attribute.
    pub readonly: bool,
}

fn info(entry: &Entry) -> Result<FileInfo, Error> {
    Ok(FileInfo {
        name: String::from_utf16(&entry.name).map_err(|_| Error::Corrupt)?,
        size: entry.stream.length,
        is_dir: entry.directory(),
        readonly: entry.readonly(),
    })
}

impl Volume {
    /// Open exFAT read-only through a caller-owned, session-bound reader.
    /// The callback must reject stale or replaced media. It receives an
    /// aligned buffer and must return an error if the full read fails.
    pub fn mount_with_reader(
        sector_count: u64,
        sector_size: usize,
        mut read: impl FnMut(u32, u16, &mut [u8]) -> Result<(), Error> + Send + 'static,
    ) -> Result<Self, Error> {
        if sector_count > u64::from(u32::MAX) + 1
            || !matches!(sector_size, 512 | 1024 | 2048 | 4096)
        {
            return Err(Error::Unsupported);
        }
        let mut scratch = Box::new(crate::context_read::Aligned([0; 4096]));
        let transfer: ReadSector = Box::new(move |lba, out| {
            crate::context_read::read_bounded(
                lba,
                out,
                sector_count,
                sector_size,
                &mut scratch,
                &mut read,
            )
        });
        let mut mounted = Mounted::open(sector_count, sector_size, transfer)?;
        mounted.data.set_max_read_sectors(READ_BYTES / sector_size);
        Ok(Self {
            mounted,
            identity: next_volume_id(),
        })
    }
    /// Open standard exFAT read-only at sector zero, in primary MBR, or in GPT.
    ///
    /// # Safety
    ///
    /// The caller must start the device and give its actual sector size and count.
    /// The device must remain available, with the same medium and contents, until
    /// this volume is dropped. The read callback must obey the `DiscInterface`
    /// buffer contract and complete the transfer before it returns.
    #[cfg(target_arch = "powerpc")]
    pub unsafe fn mount(
        disc: &'static DiscInterface,
        sector_count: u64,
        sector_size: usize,
    ) -> Result<Self, Error> {
        // SAFETY: The caller supplies the read contract documented above.
        unsafe { Self::mount_read(disc, sector_count, sector_size, false) }
    }

    /// Open a volume read-only, allowing a single valid exFAT boot copy.
    /// This does not repair the device. Two valid but conflicting boot copies
    /// are still rejected; this is for recovery, not ordinary mounting.
    ///
    /// # Safety
    /// Same device requirements as [Self::mount].
    #[cfg(target_arch = "powerpc")]
    pub unsafe fn mount_recovery(
        disc: &'static DiscInterface,
        sector_count: u64,
        sector_size: usize,
    ) -> Result<Self, Error> {
        // SAFETY: The caller supplies the same read contract as mount.
        unsafe { Self::mount_read(disc, sector_count, sector_size, true) }
    }

    #[cfg(target_arch = "powerpc")]
    unsafe fn mount_read(
        disc: &'static DiscInterface,
        sector_count: u64,
        sector_size: usize,
        recovery: bool,
    ) -> Result<Self, Error> {
        if sector_count > u64::from(u32::MAX) + 1 {
            return Err(Error::Unsupported);
        }
        let read = disc.read_sectors.ok_or(Error::Unsupported)?;
        let mut scratch = Box::new(crate::context_read::Aligned([0; 4096]));
        let transfer: ReadSector = Box::new(move |lba, out| {
            crate::context_read::read_bounded(
                lba,
                out,
                sector_count,
                sector_size,
                &mut scratch,
                |sector, count, buffer| {
                    // SAFETY: the mount caller guarantees the DiscInterface contract;
                    // read_bounded supplies an aligned, validated buffer and range.
                    if unsafe { read(sector, u32::from(count), buffer.as_mut_ptr().cast()) } {
                        Ok(())
                    } else {
                        Err(Error::Io)
                    }
                },
            )
        });
        let mut mounted = if recovery {
            Mounted::open_read(sector_count, sector_size, transfer, true)?
        } else {
            Mounted::open(sector_count, sector_size, transfer)?
        };
        mounted.data.set_max_read_sectors(READ_BYTES / sector_size);
        Ok(Self {
            mounted,
            identity: next_volume_id(),
        })
    }

    /// Mount a writable exFAT volume at sector zero or in a primary MBR partition.
    ///
    /// Writes are synchronous. The volume reports success only after each sector
    /// write callback succeeds. A device without a write callback is rejected.
    ///
    /// # Safety
    ///
    /// The caller must start the device and give its actual sector size and count.
    /// The device must remain available, with the same medium, until this volume
    /// is dropped. Both callbacks must obey the `DiscInterface` buffer contract.
    #[cfg(target_arch = "powerpc")]
    pub unsafe fn mount_writable(
        disc: &'static DiscInterface,
        sector_count: u64,
        sector_size: usize,
    ) -> Result<Self, Error> {
        let read = disc.read_sectors.ok_or(Error::Unsupported)?;
        let write = disc.write_sectors.ok_or(Error::ReadOnly)?;
        Self::mount_writable_with_io(
            sector_count,
            sector_size,
            move |sector, out| {
                // SAFETY: the caller guarantees the DiscInterface contract.
                unsafe { read(sector, 1, out.as_mut_ptr().cast()) }
                    .then_some(())
                    .ok_or(Error::Io)
            },
            move |sector, input| {
                // SAFETY: the caller guarantees the DiscInterface contract.
                unsafe { write(sector, 1, input.as_ptr().cast()) }
                    .then_some(())
                    .ok_or(Error::Io)
            },
        )
    }

    /// Mount writable exFAT through synchronous, session-bound callbacks.
    /// Each callback receives one aligned sector, and must return transfer errors.
    pub fn mount_writable_with_io(
        sector_count: u64,
        sector_size: usize,
        mut read: impl FnMut(u32, &mut [u8]) -> Result<(), Error> + Send + 'static,
        mut write: impl FnMut(u32, &[u8]) -> Result<(), Error> + Send + 'static,
    ) -> Result<Self, Error> {
        if sector_count > u64::from(u32::MAX) + 1
            || !matches!(sector_size, 512 | 1024 | 2048 | 4096)
        {
            return Err(Error::Unsupported);
        }
        let mut scratch = Box::new(crate::context_read::Aligned([0; 4096]));
        let transfer_read: ReadSector = Box::new(move |lba, out| {
            crate::context_read::read_bounded(
                lba,
                out,
                sector_count,
                sector_size,
                &mut scratch,
                |sector, count, buffer| {
                    if count != 1 {
                        return Err(Error::Io);
                    }
                    read(sector, buffer)
                },
            )
        });
        let mut scratch = Box::new(crate::context_read::Aligned([0; 4096]));
        let transfer_write: WriteSector = Box::new(move |lba, input| {
            let sector = u32::try_from(lba).map_err(|_| Error::Io)?;
            if lba >= sector_count || input.len() != sector_size {
                return Err(Error::Io);
            }
            let aligned = &mut scratch.0[..sector_size];
            aligned.copy_from_slice(input);
            write(sector, aligned)
        });
        Mounted::open_writable(sector_count, sector_size, transfer_read, transfer_write).map(
            |mounted| Self {
                mounted,
                identity: next_volume_id(),
            },
        )
    }

    /// Return metadata for a path relative to the root. Use `/` for the root.
    pub fn stat(&mut self, path: &str) -> Result<FileInfo, Error> {
        info(&self.mounted.lookup(path)?)
    }

    /// Visit the immediate children of a directory, in on-disk order.
    ///
    /// Each name and entry set is checked before the callback. Use `stat` or
    /// `open` to validate a child's allocation. A later read error can stop the
    /// listing after some callbacks have already run.
    pub fn visit_dir(&mut self, path: &str, mut visit: impl FnMut(FileInfo)) -> Result<(), Error> {
        let dir = self.mounted.lookup(path)?;
        if !dir.directory() {
            return Err(Error::NotDirectory);
        }
        let at_root = dir.name == [u16::from(b'/')];
        let mut walk = Directory::new(dir.stream);
        while let Some(entry) = self.mounted.next_file(&mut walk, at_root)? {
            visit(info(&entry)?);
        }
        Ok(())
    }

    /// Validate a file's allocation and open it at offset zero.
    pub fn open(&mut self, path: &str) -> Result<File<'_>, Error> {
        let entry = self.mounted.lookup(path)?;
        if entry.directory() {
            return Err(Error::IsDirectory);
        }
        Ok(File {
            volume: &mut self.mounted,
            entry,
            cursor: Cursor::default(),
            position: 0,
        })
    }

    /// Open a file with cursor state that does not borrow the volume.
    ///
    /// Use `read_handle` and `seek_handle` to operate on the returned handle.
    /// A volume can own several handles at the same time. Dropping a handle
    /// closes it without I/O.
    pub fn open_handle(&mut self, path: &str) -> Result<ReadHandle, Error> {
        let entry = self.mounted.lookup(path)?;
        if entry.directory() {
            return Err(Error::IsDirectory);
        }
        Ok(ReadHandle {
            identity: self.identity,
            entry,
            cursor: Cursor::default(),
            position: 0,
        })
    }

    /// Create an empty file and open it for reading and writing.
    pub fn create_file(&mut self, path: &str) -> Result<ReadHandle, Error> {
        let entry = self.mounted.create_file(path)?;
        Ok(ReadHandle {
            identity: self.identity,
            entry,
            cursor: Cursor::default(),
            position: 0,
        })
    }

    /// Delete a directory and its descendants on a validated writable volume.
    /// The root is not removable. A write failure can leave the volume dirty.
    /// Independent handles are invalidated when the directory tree changes.
    pub fn remove_directory_tree(&mut self, path: &str) -> Result<(), Error> {
        let result = self.mounted.remove_directory_tree(path);
        if result.is_ok() || self.mounted.write_blocked {
            self.identity = next_volume_id();
        }
        result
    }

    /// Move a handle to an absolute byte offset.
    pub fn seek_handle(&self, handle: &mut ReadHandle, position: u64) -> Result<(), Error> {
        self.check_handle(handle.identity)?;
        handle.position = position;
        Ok(())
    }

    /// Return the file size for a handle.
    pub fn handle_len(&mut self, handle: &mut ReadHandle) -> Result<u64, Error> {
        self.check_handle(handle.identity)?;
        self.refresh_read_handle(handle)?;
        Ok(handle.entry.stream.length)
    }

    /// Read a handle and advance its independent cursor.
    pub fn read_handle(&mut self, handle: &mut ReadHandle, out: &mut [u8]) -> Result<usize, Error> {
        self.check_handle(handle.identity)?;
        self.refresh_read_handle(handle)?;
        let count = self.mounted.data.read(
            handle.entry.stream,
            &mut handle.cursor,
            handle.position,
            out,
        )?;
        handle.position = handle
            .position
            .checked_add(count as u64)
            .ok_or(Error::Corrupt)?;
        Ok(count)
    }

    fn refresh_read_handle(&mut self, handle: &mut ReadHandle) -> Result<(), Error> {
        // The entry and allocation were validated by open_handle. Only a
        // writable mount can change them while this handle is live.
        if self.mounted.data.is_writable() {
            self.mounted.refresh_entry(&mut handle.entry)?;
        }
        Ok(())
    }

    /// Write bytes at the current offset, growing the file when required.
    pub fn write_handle(&mut self, handle: &mut ReadHandle, input: &[u8]) -> Result<usize, Error> {
        self.check_handle(handle.identity)?;
        let count = self.mounted.write_file(
            &mut handle.entry,
            &mut handle.cursor,
            handle.position,
            input,
        )?;
        handle.position = handle
            .position
            .checked_add(count as u64)
            .ok_or(Error::InvalidHandle)?;
        Ok(count)
    }

    /// Set a file's length and persist zeroes in any newly exposed range.
    pub fn truncate_handle(&mut self, handle: &mut ReadHandle, length: u64) -> Result<(), Error> {
        self.check_handle(handle.identity)?;
        self.mounted.truncate_file(&mut handle.entry, length)
    }

    /// Verify the volume is online and that all synchronous writes completed.
    pub fn sync_handle(&self, handle: &ReadHandle) -> Result<(), Error> {
        self.check_handle(handle.identity)?;
        if self.mounted.write_blocked {
            Err(Error::Dirty)
        } else {
            Ok(())
        }
    }

    /// Open a directory with cursor state that does not borrow the volume.
    pub fn open_dir_handle(&mut self, path: &str) -> Result<DirectoryHandle, Error> {
        let entry = self.mounted.lookup(path)?;
        if !entry.directory() {
            return Err(Error::NotDirectory);
        }
        Ok(DirectoryHandle {
            identity: self.identity,
            walk: Directory::new(entry.stream),
            at_root: entry.name == [u16::from(b'/')],
        })
    }

    /// Return the next directory entry, or `None` when iteration is complete.
    pub fn next_dir_handle(
        &mut self,
        handle: &mut DirectoryHandle,
    ) -> Result<Option<FileInfo>, Error> {
        self.check_handle(handle.identity)?;
        self.mounted
            .next_file(&mut handle.walk, handle.at_root)?
            .as_ref()
            .map(info)
            .transpose()
    }

    fn check_handle(&self, identity: u32) -> Result<(), Error> {
        if identity == self.identity {
            Ok(())
        } else {
            Err(Error::InvalidHandle)
        }
    }
}

/// An independent file cursor owned by a volume.
pub struct ReadHandle {
    identity: u32,
    entry: Entry,
    cursor: Cursor,
    position: u64,
}

impl ReadHandle {
    // A failed post-read session check must not consume bytes. Save only
    // the cursor, not the potentially long allocated UTF-16 file name.
    pub(crate) fn try_advance<T>(
        &mut self,
        op: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let saved = (self.position, self.cursor.clone());
        op(self).inspect_err(|_| (self.position, self.cursor) = saved)
    }

    /// Return the read-only attribute from the most recent entry refresh.
    pub fn is_readonly(&self) -> bool {
        self.entry.readonly()
    }
}

/// An independent directory cursor owned by a volume.
pub struct DirectoryHandle {
    identity: u32,
    walk: Directory,
    at_root: bool,
}

impl DirectoryHandle {
    pub(crate) fn try_advance<T>(
        &mut self,
        op: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let saved = self.walk.clone();
        op(self).inspect_err(|_| self.walk = saved)
    }
}

/// An open file that borrows the volume until it is dropped.
pub struct File<'a> {
    volume: &'a mut Mounted<ReadSector>,
    entry: Entry,
    cursor: Cursor,
    position: u64,
}

impl File<'_> {
    /// Move to an absolute offset. Reads at or past the file length return zero bytes.
    pub fn seek(&mut self, position: u64) {
        self.position = position;
    }

    /// Read at the current offset and advance by the number of bytes read.
    ///
    /// Bytes between the valid data length and the end of the file read as zero.
    /// A device failure leaves the offset unchanged and can modify the buffer
    /// before returning the error.
    pub fn read(&mut self, out: &mut [u8]) -> Result<usize, Error> {
        let count =
            self.volume
                .data
                .read(self.entry.stream, &mut self.cursor, self.position, out)?;
        self.position += count as u64;
        Ok(count)
    }

    /// Write bytes to an already allocated range in a writable volume.
    pub fn write(&mut self, input: &[u8]) -> Result<usize, Error> {
        let count =
            self.volume
                .write_file(&mut self.entry, &mut self.cursor, self.position, input)?;
        self.position = self
            .position
            .checked_add(count as u64)
            .ok_or(Error::InvalidHandle)?;
        Ok(count)
    }
}
