# Shared Mii SDK

The `ogc-mii` crate provides Rust Mii records, databases, resource parsing,
and rendering. Wii builds also provide native graphics and a guarded Wii
Remote storage path. HBC can share these implementations instead of keeping
its own copies of the record and native-model logic.

Use synthetic records for development tests. The optional reference comparison
uses an authorized `RFL_Res.dat` resource file, not a personal Mii database.
The SDK does not distribute that file.

Run `cargo test -p ogc-mii` for host tests. Use the `mii_sdk` example as the
starting point for a new application. The scoped Dolphin `mii_probe` passed
24 checks; five focused HBC scenarios passed separately. These results do
not verify physical Wii rendering, native Mii import, or Wii Remote
EEPROM persistence. See [hardware evidence](hardware-api-validation.csv).

## Migrate full-frame captures

Pass the width and height to `mii_capture` as one `(width, height)` tuple.
Replace the two size arguments in existing Rust calls:

```rust
// Before
mii_capture(&model, pose, width, height, margin, stretch_x, clear, dst)?;

// After
mii_capture(&model, pose, (width, height), margin, stretch_x, clear, dst)?;
```

Keep the destination buffer 32-byte aligned. The pixel format and the order
of the other arguments do not change. `mii_icon` and `mii_icon_fx` are
unchanged.

### Rectangular capture check

A scoped diagnostic called the old and new capture signatures with the
same synthetic model and pose in Wii Dolphin NoGUI 2609b-dirty with
Metal. Both 64 × 48 outputs had 81 opaque colored pixels, matching
bounds from (28, 28) through (35, 43), and byte hash (FNV-1a)
`8a690464`. The trailing buffer canary stayed intact. Zero width,
zero height, and a short buffer each returned `MiiError::Arg` without
writing to the buffer. This comparison verifies the scoped capture
assertions, not full graphics parity. The same fixture produced an
all-transparent icon in both builds, so neither mixed graphics run
passed as a whole.

The diagnostic extended
[`mii_probe`](../probes/ogc-system-probe/src/mii_probe.rs) in scratch
with synthetic fixtures from HBC
`79223e6dc9f9de996d68ba7981c7cd737e11db23`. No assets were added to WRS.
Normal-mode diagnostic DOL SHA-256:
`dd38314d82378c4add3d4acd48d9a30e090ccfb7703a0abdcb98f23cce2dfec5`
before the signature change and
`8d767ef01eff11089c02b6b9126deb4bfd7463cda2f72e5077c8d7c6f5c2a228`
after. Neither run tested physical rendering.
