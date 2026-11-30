# Wii SD BlockDevice production run (2026-11-29)

- Probe variant: `wiisd_probe`, production `SdBlockDevice` path.
- Dolphin: configured Wii SD card with writes enabled; private 32 MiB zero-filled image.
- Fixture image SHA-256 before/after: `83ee47245398adee79bd9c0a8bc57b821e92aba10f5f9ade8a5d1fae4d8c4302` (unchanged source; Dolphin writes its private copy).
- DOL SHA-256: `d4b5db48469631be04d7db5bba97488a697f0426be459f23d3aa735169005306`.
- Result: 26 pass, 0 fail.
- Named BlockDevice checks: fixture geometry; original-sector read; known-byte write; synchronous flush; out-of-range rejection; interface shutdown and reopen; exact bytes after reopen; restoration of original sector.
- Limit: Dolphin does not expose a valid SD CSD, so the probe supplies the independently verified fixture capacity (65,536 sectors) through the explicit-capacity unsafe constructor. The convenience constructor that reads CSD remains unavailable in this emulator.

See the adjacent `*-result.json`, `*-probe.log`, and `*-transport.sha256` files for raw evidence.
