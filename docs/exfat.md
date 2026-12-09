# exFAT

The `ogc-exfat` crate reads and writes exFAT volumes on a Wii block device.
Read-only mounts find standard exFAT at sector zero, in primary MBR type
`0x07`, or in a GPT Basic Data or Linux filesystem partition. GPT reads verify
the primary header and entry-array CRCs and bound partition LBAs to the actual
device geometry. GPT writes, extended MBR, and dual-FAT TexFAT are unsupported. It validates the main and backup boot regions, the allocation bitmap,
and the up-case table. File lookup uses the volume's up-case table. File sizes
and offsets use 64 bits.

The application starts the device before it mounts the volume. Give the mount
the device's sector count and sector size. `DiscInterface` does not provide
this geometry. The Wii SD driver exposes `ogc_wiisd::sector_count()`. It returns
`None` when the CSD format is unsupported. Dolphin does not provide a usable
CSD, so the probe runner uses the bounded image size. Keep the medium connected
while the volume is open, then shut down the device after dropping the volume.

Use `Volume::mount` for ordinary read-only access. `Volume::mount_recovery`
is an explicit read-only salvage option when only one exFAT boot copy is valid.
It never repairs the image. Ordinary mounts still check both copies.

The experimental `Volume::mount_writable` rejects a dirty volume or one marked
with media failures. It is not a general write-safety guarantee. The
mount sets this flag before it changes file data or metadata. A successful
operation clears the flag after all its sector writes complete. If a sector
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
USB and HBC integration are not part of this SDK change.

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

## Strict SD writes and guarded child probe

`mount_sd_exfat_writable` is an explicit, exFAT-only opt-in. It never mounts
FAT and requires capacity supplied by the initialized card's CSD.
`write_new_file` performs exclusive creation, writes the complete buffer,
and checks the medium after writes. Existing files are not replaced. A
failed write can leave a partial file or a dirty volume; there is no unlink,
atomic replace, or power-loss durability guarantee.

The separate `exfat_write_fixture_probe` tests explicit read-only refusal,
exclusive-name collision, a 6,200-byte write spanning clusters, and exact
readback after unmount/remount. Its unsafe capacity override is reserved for
the host-verified 64 MiB disposable Dolphin image and is never inferred from
exFAT metadata. HBC's launch harness runs an independent `fsck.exfat -n` on
the modified clone. This doesn't validate SD identity or reinsertion on
physical hardware, or enable HBC's own screenshot/settings writes.
