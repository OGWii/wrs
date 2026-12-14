# Wii Rust std developer preview

This preview builds the locked Hello Wii starter and verifies its application
lifecycle in Dolphin. It does not claim a general-purpose Wii standard library
or physical hardware acceptance.

## From SDK checkout to an HBC app folder

Use a clean SDK Git checkout. Install the pinned compiler, Rust sources and
development tools before going offline, and populate the Cargo cache. Run
these commands from the SDK root. Set `work` to an existing, private scratch
directory outside both the SDK and application tree; the named children must
not exist yet.

```sh
python3 scripts/wii-std-package.py doctor
python3 scripts/wii-std-package.py new "$work/hello project"
python3 scripts/wii-std-package.py package "$work/hello project" "$work/sd-package" --sd
python3 scripts/wii-std-package.py verify "$work/sd-package"
```

Omit `--sd` for the default app. The SD variant requires disposable FAT media.
Only the `apps/hello-wii/` directory is the deployable app. The local receipts
identify the source, toolchain, DOL, metadata, and matching ELF. Keep the
receipts and the original build output while verifying; do not distribute
machine-local paths from the raw build manifest. The non-Git input contract is
limited to the locked standalone starter shape. Retain an independent Git
project for applications that need extra sources or unsupported inputs.

## HBC acceptance in Dolphin

Use an unmodified HBC tools checkout and the exact reference WAD, sibling
return stub and Dolphin expected by the runner. These are explicit local inputs;
the SDK does not fetch or install them on real hardware. The test creates a
disposable emulator profile and verifies the installed HBC identity. Set
`hbc_tools`, `hbc_wad`, `dolphin` and `llvm_nm` to their local paths.

```sh
python3 scripts/check-hello-wii-hbc.py \
  --hbc-tools "$hbc_tools" --wad "$hbc_wad" --dolphin "$dolphin" \
  --package-root "$work/sd-package" --source "$work/hello project" \
  --scratch "$work" --out "$work/sd-hbc-result" --mode sd --llvm-nm "$llvm_nm"
```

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
