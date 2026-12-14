# Hello Wii: an independent Rust std application

This package owns its Cargo workspace. It uses the SDK's standard-library
runtime on the Wii target, not a probe entry point. A worker converts a byte
vector to uppercase and sends it through a mutex. The main thread joins the
worker, checks the exact bytes, writes the message to the console and returns
an exit code. The SDK owns startup, the allocator, thread cleanup and loader
handoff. The app does not use randomized collections, entropy or networking.

## Build from the SDK root

Use the SDK's [build instructions](../../docs/wii-std-application.md).
The installed `nightly` alias must match [the source lock](../../rust-std/source-lock.json).
Compare the full commit from `rustup run nightly rustc -Vv`, not just its
date. Install matching Rust sources and LLVM tools before working offline.
The commands below assume a populated Cargo cache.

```sh
export CARGO_NET_OFFLINE=true
cargo test --locked --manifest-path examples/hello-wii/Cargo.toml
cargo xtask build-wii-std-sysroot
cargo xtask build-wii-std-app hello-wii --bin hello-wii \
  --manifest-path examples/hello-wii/Cargo.toml --output target/hello-wii.dol
```

The host tests use an owned temporary directory. They check the worker,
byte-for-byte file round trip, refusal to overwrite an existing file and
cleanup errors. They do not exercise Wii drivers. A normal build does not
touch SD. Its expected display is:

```text
Worker joined: HELLO, WII!
SD: not selected.
```

## Optional SD check

Designate only a disposable FAT32 SD card, not exFAT or a personal card.
Set `card` to its verified mount point. Never reuse an existing test directory.

```sh
mkdir "${card:?}/WIISTD" && printf 'HELLO-WII\n' > "$card/WIISTD/ALLOW.TXT"
```

The app mounts SD and requires that exact marker (including the final LF)
before attempting file creation. It leaves the marker in place for repeat
launches. It **creates a new** `sd:/WIISTD/hello-wii.tmp`, writes the worker result, syncs the file, closes it,
reopens it, compares every byte, deletes only its file and unmounts SD.
An existing file, missing medium, data mismatch or cleanup error is a
failure. Never remove a file from a previous run automatically.

```sh
cargo xtask build-wii-std-app hello-wii --bin hello-wii \
  --manifest-path examples/hello-wii/Cargo.toml --features sd \
  --output target/hello-wii-sd.dol
```

On success, the second line reads:
`SD: 11 bytes match. File removed. Volume unmounted.`
The Wii build holds the result for two seconds before returning. Return from main and return to HBC are different
checks. Verify the latter separately with the same DOL on the console.

## Hardware checklist

Start with the [one-command developer preview](../../docs/wii-std-developer-preview.md#from-sdk-checkout-to-an-hbc-app-folder).
Use a known working Homebrew Channel (HBC) and a dedicated test card. This is
a normal app, not a channel installer or recovery-enabled diagnostic.

1. From the SDK root, run `python3 scripts/wii-std-package.py verify "../Wii demo/package"`
   (substitute `../Wii SD demo/package` for the marked build). Record the DOL
   SHA-256, SDK revision, console model, IOS, HBC version and media. Use
   `package.json` to compare the hashes of the two deployed files after copying.
2. Copy the package's `apps/hello-wii/` folder into the card's `apps/` folder
   only if that destination is unused. Use one build per fixture. Prepare
   the marker above **only** for the opt-in FAT32 test. Safely eject.
3. Select **Hello Wii** (or **Hello Wii (SD test)**) in HBC. Record the worker
   line and second line shown above. The app holds the result for two seconds.
   A successful build or a launch alone is not a test pass.
4. Confirm HBC returns to the browser without intervention. Check input by
   opening details and launching the app again. Record each return separately.
5. For the marked variant, power down safely and check the marker is unchanged
   and the temporary file absent. The on-screen comparison matters: absence
   alone does not prove the write. For a collision test on a separate owned
   fixture place the 11 bytes `KEEP INTACT` (no newline) in `WIISTD/hello-wii.tmp`.
   Expect a file-exists error, return to HBC and an unchanged sentinel. Missing
   or malformed markers must never authorize creation. Keep unexpected files
   for review rather than deleting them.

## Verification scope

The supplied runner tests the HBC and return stub pinned in its source,
using disposable Dolphin profiles. It checks app output, runtime status,
HBC relaunch, browser input and the FAT image independently. Results for that
loader do not establish behavior on another HBC build or physical hardware.
A successful create/reopen/remove check is not proof of persistence across
a power cycle. This example makes no USB or exFAT claim.
