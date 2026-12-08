# Nintendont launch configuration

`ogc-nincfg` parses and writes the 548-byte, big-endian `NIN_CFG` layout.
It is allocation-free, has no dependencies, and does not perform I/O or
interpret paths as UTF-8. It is not a native Rust struct ABI. Use the
codec at the byte boundary without casting pointers between C and Rust.

| Record | Pinned reference | Supported scope |
| --- | --- | --- |
| v11 | Nintendont 6.510, [7a18345](https://github.com/FIX94/Nintendont/blob/7a183459939653cb7bcf59ab137c2758a9f9fae0/common/include/CommonConfig.h) | Read and write the current configuration shape. |
| v10 | USB Loader GX, [e25c4f3](https://github.com/wiidev/usbloadergx/blob/e25c4f3501ed957b7db73f79c51fdf00715ab2e2/source/GameCube/NIN_Config.h) | Read and write the current GX configuration shape; explicitly migrate a v10 file record to v11. |

The argument handoff and on-disk file are distinct contracts. Pinned USB
Loader GX [builds the v10 record](https://github.com/wiidev/usbloadergx/blob/e25c4f3501ed957b7db73f79c51fdf00715ab2e2/source/usbloader/GameBooter.cpp)
for Nintendont revision 6.493 or later. Pinned Nintendont [checks for
exactly its current version in its argument handoff](https://github.com/FIX94/Nintendont/blob/7a183459939653cb7bcf59ab137c2758a9f9fae0/loader/source/main.c),
and [migrates v10 in its file-read path](https://github.com/FIX94/Nintendont/blob/7a183459939653cb7bcf59ab137c2758a9f9fae0/loader/source/global.c).
This crate does not implement argument packing, transport selection,
version detection, or stock boot interoperability. Versions 1–9 are
unsupported. `NinConfig::migrate_v10_to_v11` clears the newly assigned
Hybrid EXI flag and zeroes a stale Wii U GamePad slot above four.
Decoding v10 allows that stale slot to preserve the original record
until it is migrated; v11 rejects it rather than silently normalizing
bad input. Both versions validate magic, exact record length, maximum
pad count and NUL terminators. Unknown flags, padding and unused path
tails are preserved.

## Repeat the ABI probe and tests

`layout-probe.c` is an SDK test harness with synthetic inputs; the two
upstream headers are fetched separately, not vendored or linked into
the Rust library. PowerPC GCC asserts the real C offsets, size,
alignment and endianness, then objcopy extracts only the initialized
record. Both fixtures are 548 bytes and contain no game image or user
data.

With the two pinned upstream checkouts available, run:

```sh
tmp=$(mktemp -d)
LIBOGC_INCLUDE=/path/to/libogc/gc \
  crates/services/ogc-nincfg/tests/fixtures/generate.sh \
  /path/to/Nintendont/common/include \
  /path/to/usbloadergx/source/GameCube \
  "$tmp"
for name in nintendont-v11 usbloader-gx-v10; do
  cmp "$tmp/$name.bin" "crates/services/ogc-nincfg/tests/fixtures/$name.bin"
done
cargo test -p ogc-nincfg
```

Use `PPC_CC` and `PPC_OBJCOPY` to override the default
`powerpc-eabi-gcc` and `powerpc-eabi-objcopy`.

| Fixture | SHA-256 |
| --- | --- |
| `nintendont-v11.bin` | `b35c36f299ebbaebf21db70a2e139f229daf0eca16589bf856dcedf4e2ac8040` |
| `usbloader-gx-v10.bin` | `2bda30cceeb886186a83c3fef52eb0b8a75dce3bd554b99d0dffe55c760d8055` |
