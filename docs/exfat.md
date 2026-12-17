# exFAT

The `ogc-exfat` crate reads and writes exFAT volumes on a Wii block device.
Read-only mounts find standard exFAT at sector zero, in primary MBR type
`0x07`, or in a GPT Basic Data or Linux filesystem partition. GPT reads verify
the primary header and entry-array CRCs and bound partition LBAs to the actual
device geometry. GPT writes, extended MBR, and dual-FAT TexFAT are unsupported. It validates the main and backup boot regions, the allocation bitmap,
and the up-case table. File lookup uses the volume's up-case table. File sizes
and offsets use 64 bits.

For a raw `Volume`, start the device first. Give the mount the device's
sector count and sector size. `DiscInterface` does not provide
this geometry. The Wii SD driver exposes `ogc_wiisd::sector_count()`. It returns
`None` when the CSD format is unsupported. Dolphin does not provide a usable
CSD, so the probe runner uses the bounded image size. Keep the medium connected
while the volume is open, then shut down the device after dropping the volume.

Use `Volume::mount` for ordinary read-only access. `Volume::mount_recovery`
is an explicit read-only salvage option when only one exFAT boot copy is valid.
It never repairs the image. Ordinary mounts require two valid copies.
When both copies are valid, their geometry and volume serial number must
agree, even in recovery mode. This includes the partition offset and FAT
length, even when a shorter FAT fits before the same cluster heap. The
backup volume flags and percent in use can be stale. A failed sector
transfer is not a recoverable checksum error.

A directory cursor rejects root-only allocation bitmap, up-case table and
volume label entries inside a subdirectory. An entry error, including a
name hash mismatch, does not advance the cursor past the invalid record.
Only a successful end of directory returns `Ok(None)`.

The experimental `Volume::mount_writable` rejects a dirty volume or one marked
with media failures. It is not a general write-safety guarantee. The
mount sets this flag before it changes file data or metadata. A successful
operation clears the flag after all its sector writes complete. If reading
the flag fails before the first write, the caller can retry. If a sector
write fails, the mount blocks further writes and leaves the dirty flag set
if it was written. If a file cannot grow because the volume lacks free space,
the operation returns an error before it changes the volume.

Newlib and `std::fs` enforce the access mode of each file handle. Writable
opens reject files with the exFAT read-only attribute. Metadata reports that
attribute.

Writable mounts support creating files in directories with free entry slots,
overwriting and extending files, appending, truncating, bitmap allocation,
contiguous-to-FAT-chain conversion, fragmented allocation, and freeing
clusters when a file shrinks. New data and newly exposed gaps are zero-filled.
Directory entry sets and their checksums are updated. A directory that has no
free entry slots cannot grow yet. Delete, rename, safe replace, and mkdir are
not supported. Fragmented growth writes FAT links before publishing allocation
bits, and truncate publishes the new entry before releasing clusters. An
interrupted operation can still leave partial metadata, an orphaned chain,
a dirty volume, or require repair. The writer does not do a filesystem-wide
ownership/cross-link check.

The Wii SD integration selects FAT or exFAT and registers exFAT as `sd:` for
Newlib and `std::fs`. File and directory handles keep the mount busy. Operations
check media state and propagate write failures. Sector writes are synchronous;
the Wii SD interface has no separate flush callback. `mount_sd_exfat_read_only` only mounts exFAT and does not open a FAT volume.
A caller can separately opt into the existing FAT backend when appropriate. GPT needs the capacity reported by the SD
driver. The legacy writable blockfs entry point requires known SD capacity;
the fixture-only override takes a separately verified backing-image size.
Sector callback completion is not assurance of power-loss durability. Native
USB write integration is not provided. Applications can opt in with
`mount_sd_exfat_writable` without acquiring a FAT mount.
`exfat_is_writable` checks the active mount mode and media state. It does
not guarantee that later I/O will succeed. Use the separate fixture mount
only when the backing image's exact sector count is known.

## Read-only examples

These Wii PowerPC snippets use `ogc-blockfs` and `ogc-exfat`. The first
reads one root entry without collecting a whole directory. A successful
`None` means an empty root, not an I/O failure. Keep the first error if
cleanup also fails.

```rust
use ogc_blockfs as blockfs;
use ogc_exfat::FileInfo;

#[derive(Debug)]
pub enum Failure<E, C> {
    Operation(E),
    Cleanup { error: C, prior: Option<E> },
}

fn finish<T, E, C>(result: Result<T, E>, close: Result<(), C>) -> Result<T, Failure<E, C>> {
    match close {
        Ok(()) => result.map_err(Failure::Operation),
        Err(error) => Err(Failure::Cleanup {
            error,
            prior: result.err(),
        }),
    }
}

pub fn first_sd_entry() -> Result<Option<FileInfo>, Failure<blockfs::Error, blockfs::Error>> {
    blockfs::mount_sd_exfat_read_only().map_err(Failure::Operation)?;
    let entry = blockfs::open_dir("/").and_then(|mut dir| dir.next_entry());
    // The directory has dropped, even when next_entry failed.
    finish(entry, blockfs::unmount_sd())
}
```

Use this SD function only when you own the entire mount lifecycle and no
SD mount exists. A matching mount can be reused, not reference-counted.
When another component owns it, borrow its mounted filesystem and leave
unmounting to that owner. A failed unmount can leave the mount live.

For USB, keep one `UsbMount::new()` in application state per slot (0 or 1).
The next snippet reuses the helper and imports above. Read-only FAT
is a distinct result. Only absence of exFAT permits FAT fallback; never
retry a corrupt or disconnected volume as FAT yourself.

```rust
use blockfs::Format;
use blockfs::usb::{MountError, OperationError, UsbMount};

#[derive(Debug)]
pub enum BrowseError {
    Mount(MountError),
    MissingVolume,
    Read(ogc_exfat::Error),
}

pub enum Root {
    Fat,
    Exfat(Option<FileInfo>),
}

pub fn first_usb_entry(
    owner: &mut UsbMount,
    slot: usize,
) -> Result<Root, Failure<BrowseError, OperationError>> {
    let result = match owner.open(slot) {
        Ok(Format::Fat) => Ok(Root::Fat),
        Ok(Format::Exfat) => match owner.exfat_mut() {
            Some(volume) => volume
                .open_dir_handle("/")
                .and_then(|mut dir| volume.next_dir_handle(&mut dir))
                .map(Root::Exfat)
                .map_err(BrowseError::Read),
            None => Err(BrowseError::MissingVolume),
        },
        Err(e) if e.operation == OperationError::Busy => {
            // This attempt did not acquire the owner's existing session.
            return Err(Failure::Operation(BrowseError::Mount(e)));
        }
        Err(e) => Err(BrowseError::Mount(e)),
    };
    // Even failed opens can leave transport cleanup pending.
    finish(result, owner.close())
}
```

On `Failure::Cleanup`, retain that owner and resolve the close failure
before reusing it. Retry `owner.close()` on the same owner, not a replacement.
Dropping `UsbMount` does not unregister FAT or close USB. Report the complete
`MountError` on open failure: it may contain an earlier cleanup error.

To preview the end of a selected file, call this while the exFAT volume is
borrowed, before closing the owner. Use volume-relative paths such as
`/notes.txt`, not a FAT device prefix. Use only the returned byte count;
discard the buffer on error. Do not carry handles across mounts.

```rust
pub fn read_tail(
    volume: &mut ogc_exfat::UsbVolume,
    path: &str,
    out: &mut [u8],
) -> Result<usize, ogc_exfat::Error> {
    let mut file = volume.open(path)?;
    let length = volume.handle_len(&mut file)?;
    volume.seek_handle(&mut file, length.saturating_sub(out.len() as u64))?;
    volume.read(&mut file, out)
}
```

## Crate boundary

`ogc-exfat` remains separate from `ogc-fat`: exFAT uses an allocation bitmap,
different directory entries, and optional contiguous extents. Both use the
existing `DiscInterface`. `ogc-blockfs` owns SD format selection, Newlib
registration, and mount handles. It does not move the IOS `/dev/fs` service or
FAT format logic.

## Repeatable checks

- `cargo test --locked -p ogc-exfat` includes primary GPT CRC checks, explicit
  boot-copy recovery, and failure injection after each sector-write boundary
  for fragmented growth and shrink on a private synthetic image. It checks
  ordering and refusal to reopen dirty volumes for writing, not automatic repair.
- `scripts/test-exfat-exfatprogs.sh` requires Linux `mkfs.exfat` and
  `fsck.exfat`. It creates disposable 512/1024/2048/4096-byte logical sector
  images, writes and remounts them with the SDK, and runs `fsck.exfat -n` before
  and after. The four sector sizes are a parser check; the Wii SD wrapper uses 512.
- The `exfat_browse_probe` DOL displays the read-only blockfs result, checks access
  to the root and refusal of a writable handle, and writes no log file. The
  optional `Fixture.txt` read applies only to the generated host fixture.

## Historical evidence

Dolphin 2609a runs use fresh private image copies. Writable runs require the
explicit `--allow-sd-image-writes` option. The source fixture remains unchanged;
the runner records the private copy's before and after hashes. Dolphin evidence
covers sector-zero and MBR images, fragmented and large files, Newlib, and
`std::fs`. It does not prove physical Wii SD behavior.

See the [writable exFAT evidence](dolphin-runs/2026-11-20-exfat-writable/README.md),
[read-only backend evidence](dolphin-runs/2026-11-20-exfat-read-only/README.md),
[Newlib mount evidence](dolphin-runs/2026-11-20-blockfs-newlib/README.md),
[`std::fs` evidence](dolphin-runs/2026-11-20-blockfs-std/README.md), and the
[FAT regression](dolphin-runs/2026-11-20-blockfs-fat-regression/suite.json).

## Guarded exFAT SD write probe

`write_new_file` creates the file exclusively, writes the full payload, and
checks the medium after writing. It never overwrites a file. A failure can
leave an incomplete file or dirty volume. This is not an atomic replace or
a guarantee of durability across power loss.

Select `exfat_write_fixture_probe` explicitly in `dolphin-validate`.
Provide an exact 64 MiB disposable exFAT SD image with a root file
`hbc-write-fixture.guard` containing the line
`WeeToolz disposable exFAT write fixture v1` and a terminating newline.
Do not place `hbc-write-check.bin` on the input. Supply `--sd-image` and
`--allow-sd-image-writes`; the runner attaches a private copy. Do not use a
physical card. The probe first checks the marker in read-only mode, then tests
exclusive create, writes across clusters, and verifies both files on a fresh
read-only mount. These checks do not verify physical Wii media behavior.

Dolphin 2609b passed all 14 checks on the marked image and refused the
unmarked image without changing a byte on its private copy. The marked
source image also stayed unchanged. Physical Wii checks remain pending.

## Front SD write protection

A reader-reported lock blocks front SD writes while the filesystem stays
readable. An unavailable lock-status query does not permit a write. A real
Wii running the SD-lock OHBC candidate returned the read-only error for a
FAT file write and left the card listing unchanged. On exFAT, a signed test
install was refused before confirmation on the locked card. The generic
storage error does not isolate the reader lock from other checks. The
unlocked comparison, signed app update, and rollback are pending and are
not part of this release.
