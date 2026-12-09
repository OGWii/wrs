# Session-bound USB exFAT verification

The read-only volume borrows the USB media session. The slot owner performs
checked cleanup. A failed USB close can leave the handle open: the owner
can retry after the read path retires, but cannot close a replacement. The
host transport test exercises the shared production session and volume with
removal during metadata and file reads, a failed mount, drop, and reselection.

The SDK read the independent C-generated 548-byte configuration from:
- macOS exFAT superfloppy, MBR, and GPT images (512-byte sectors, 4096-byte clusters).
- A Linux exfatprogs 1.3.1 superfloppy (4096-byte sectors and clusters), populated
  with relan/exfat 1.4.0. Independent fsck reported clean. The SDK left the
  image unchanged: SHA-256
  `8dfdb2f1b2c13352d6eb5fe76cc15c25661902f5626a8518abd3a6b874a58477`.

Host tests: 58 passed; three fixture-dependent tests are ignored by default.
The session-volume test and exact-byte image tests ran separately. The legacy
image write round trip does not establish independently populated read evidence.
Host Clippy passed. The opt-in `usb-exfat-read-probe` compiled for PowerPC.
Dolphin did not provide an image-backed USB transport; Wii runtime is unverified.
This does not enable exFAT writes or establish Starlet game-image access.
