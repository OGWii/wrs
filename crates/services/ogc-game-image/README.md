# Read-only game images

`ReadAt` reads a mounted file, host fixture, or other bounded source by byte
offset. `read_exact_at` retries short progress and reports early EOF.
`SplitImage` borrows a caller-ordered list of segments, with no allocation
or filename discovery; use it for one file or many. Do not change segment
contents or sizes while using a split image. Once an exact read fails, discard
the requested output even if it contains a partially read prefix.

For PowerPC, enable `fat` for `FatImage` (FAT on already mounted SD/USB)
or `blockfs` for `BlockFsImage` (the SDK's already mounted exFAT SD
backend). These adapters open read-only and use the existing filesystem
cursor and I/O. Portable decoding does not require either backend.

`GameCubeHeader` checks the raw GameCube magic and returns the 6-byte ID,
disc number, revision, and raw streaming fields. The expected prefix layout
matches [libogc’s disc ID fields](https://github.com/devkitPro/libogc/blob/master/gc/ogc/dvd.h)
and Dolphin’s [disc magic constants](https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/DiscIO/DiscUtils.h).
Recognizing this prefix does not validate a disc or make it bootable.
WBFS, compressed containers, disc filesystem parsing, and launch are not
implemented here.

For a host file probe, pass the actual segments in order:

```sh
cargo run --locked -p ogc-game-image --example inspect_gamecube_image -- first.iso second.iso
```

Use a single argument for a single-file disc. The program reads and prints
the header or exits nonzero; it does not alter either file or mount a device.
