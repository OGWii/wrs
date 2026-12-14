# Wii Rust std developer preview

This preview builds the locked Hello Wii starter and verifies its application
lifecycle in Dolphin. It does not claim a general-purpose Wii standard library
or physical hardware acceptance.

**Check [nine common porting limits](wii-std-compatibility.md) first.**
A default `HashMap` or `HashSet` can compile and then abort at construction.
Use `BTreeMap` or `BTreeSet` for ordered keys.

## From SDK checkout to an HBC app folder

From a clean SDK Git checkout, [prepare the pinned toolchain and offline
cache](wii-std-application.md#offline-developer-preview). Use a new sibling
directory outside any other Git checkout. From the SDK root run:

```sh
python3 scripts/wii-std-package.py demo "../Wii demo"
```

This creates an independent Cargo project in `../Wii demo/source/`, builds it,
and verifies the package in `../Wii demo/package/`. It never installs or runs
the app. The default demo uses a worker thread and console output; **the app
does not mount or write storage**. HBC still needs a way to load it.

For the [optional marked FAT32 test](../examples/hello-wii/README.md#optional-sd-check),
use a separate new destination and opt in:

```sh
python3 scripts/wii-std-package.py demo "../Wii SD demo" --sd
```

Only `package/apps/hello-wii/` is deployable. Both variants share that folder
name: use one at a time and never overwrite an existing app. Keep the local
build and package receipts for verification, not distribution. See the
[hardware checklist](../examples/hello-wii/README.md#hardware-checklist)
for the expected output, failure cases and separate return checks. To edit
and repackage this source, use the [standalone build workflow](wii-std-application.md).
The source must keep its relative path to this SDK.

## HBC acceptance in Dolphin

Run one HBC emulator at a time on an isolated test network. The runner's
`--port` selects only the debugger socket. The emulated HBC can also listen
on TCP 4299, including on the host's network interface. Do not start another
HBC run or send Wiiload traffic until the emulator has exited. The listener
can disappear temporarily while an app runs.

Use an unmodified HBC tools checkout and the exact reference WAD, sibling
return stub and Dolphin expected by the runner. These are explicit local inputs;
the SDK does not fetch or install them on real hardware. The test creates a
disposable emulator profile and verifies the installed HBC identity. Set
`hbc_tools`, `hbc_wad`, `dolphin` and `llvm_nm` to their local paths.

```sh
python3 scripts/check-hello-wii-hbc.py \
  --hbc-tools "$hbc_tools" --wad "$hbc_wad" --dolphin "$dolphin" \
  --package-root "../Wii demo/package" --source "../Wii demo/source" \
  --scratch "$work" --out "$work/default-hbc-result" --mode default --llvm-nm "$llvm_nm"
```

Use Python 3.11+ for this runner. Set `work` to an existing private scratch
directory and each output to a new path. For the marked variant, use the
two paths under `../Wii SD demo` and change the mode to `sd` or `collision`.

Read `result.json`, `run.json` and the raw log. A pass requires the worker's
output and return status, HBC returning through IOS, working menu input, and a
second full launch of the same app. The SD run checks the file bytes and
removal using the emulator's private FAT fixture. Run the SD package in
`collision` mode to confirm it rejects an existing file and preserves its
content. The package's own metadata is copied unchanged. The preview
intentionally keeps the loader's current IOS for app startup; it does not
validate an app-requested IOS reload.

## Evidence limits

A clean build, execution in Dolphin, HBC return and physical hardware
acceptance are separate facts. Keep the exact artifact hash with every
execution. Even portable path remapping is not a general guarantee that a
different SDK checkout produces identical bytes. The separate preview evidence
adapter currently accepts clean SDK-root app builds, not standalone packages;
the package runner's raw report is evidence for the standalone package.

On Wii, verify the same accepted DOL from an installed HBC, the SD result and
failure behavior with disposable media, normal loader return, menu input and
the next launch. Record console model, IOS and media with the result. Do not
label a Dolphin result a physical pass.
