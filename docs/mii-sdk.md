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
