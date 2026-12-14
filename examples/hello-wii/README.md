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

Use only a disposable FAT SD fixture. The app mounts SD, **creates a new**
`sd:/hello-wii.tmp`, writes the worker result, syncs the file, closes it,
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
The app returns immediately. The loader can replace the display before
you can read the text. Return from main and return to HBC are different
checks. Verify the latter separately with the same DOL on the console.

## Build a separate application checkout

Start with the SDK cloned as `sdk` in a directory with no enclosing Git
repository. From that SDK root, create a new adjacent project. The SDK
[starter helper](../../docs/wii-std-application.md) can now create and
package the app without Git. The commands below use Git as an alternative.
They create a local commit only in the new application repository.

```sh
set -eu
export CARGO_NET_OFFLINE=true
app="../external demo"
mkdir "$app"
mkdir "$app/src"
cp examples/hello-wii/src/main.rs "$app/src/"
sed 's|../../crates/|../sdk/crates/|g' examples/hello-wii/Cargo.toml > "$app/Cargo.toml"
cp examples/hello-wii/Cargo.lock "$app/Cargo.lock"
git -C "$app" init
git -C "$app" add Cargo.toml Cargo.lock src/main.rs
git -C "$app" commit -m "Create standalone Wii std app"
cargo xtask build-wii-std-app hello-wii --bin hello-wii \
  --manifest-path "$app/Cargo.toml" --output target/external-default.dol
cargo xtask build-wii-std-app hello-wii --bin hello-wii \
  --manifest-path "$app/Cargo.toml" --features sd --output target/external-sd.dol
```

Read each adjacent `*.manifest.json` for the compiled sources, enabled
features, DOL hash and matching ELF path. Preserve the application's lockfile.
An offline build does not populate an empty dependency cache.

## Verification status

The default and `sd` builds ran in Dolphin 2609b with private profiles.
Both displayed the worker result and exited Rust main with status zero.
The SD build matched all 11 bytes after reopening the file, then removed
it and unmounted the volume. Without an SD card, that build returned status
one. A separate collision test kept the existing file intact.

The Dolphin tests started the DOL directly. They do not prove launch or
return through an installed Homebrew Channel. On a real Wii, run the
default build from HBC, then run the SD build with a disposable FAT card.
Confirm the worker output, the SD operation, and that HBC returns and can
start a second application. No physical Wii run is recorded for this example.
