# WRS — Wii Rust SDK

<img src="docs/wrs-icon.png" width="128" height="128" alt="WRS icon with a white motion controller inside an orange gear">

Build native Wii homebrew in Rust. This SDK provides a PowerPC runtime,
hardware and system services, and Rust interfaces alongside libogc-compatible
APIs. It also supports a smaller set of shared services on GameCube.

**New: a Wii `std` developer preview.** Start with a small Rust application,
build a Wii `boot.dol`, and produce an app folder for the Homebrew Channel.
The preview uses a pinned custom target; it is not a built-in Rust target
or a full implementation of the standard library.

## Try the Wii preview

Start with the [developer preview guide](docs/wii-std-developer-preview.md).
The [Hello Wii example](examples/hello-wii) runs a Rust worker, prints its result,
and exits. The optional SD build writes, reads back, and removes its own test
file. It refuses to overwrite an existing file.

Once the pinned toolchain and offline dependencies are available, run these
commands from the SDK root. Set `work` to an existing scratch directory outside
the checkout. Both output paths must be new.

```sh
python3 scripts/wii-std-package.py doctor
python3 scripts/wii-std-package.py new "$work/hello-wii"
python3 scripts/wii-std-package.py package "$work/hello-wii" "$work/package"
python3 scripts/wii-std-package.py verify "$work/package"
```

The new app does not need its own Git repository. Copy only
`package/apps/hello-wii/` when you need the Homebrew Channel app folder.
Keep the local build receipt for verification. The Dolphin acceptance runner
requires a separately supplied, matching test fixture and tool checkout; it
is not needed to build or package the app.

## What is verified

| Check | Result for the developer preview |
| --- | --- |
| Build and packaging | Both default and SD packages built from a locked standalone project. |
| Dolphin launch and return | Installed Homebrew Channel launched both exact packages, accepted menu input after return, and launched each package a second time. |
| Dolphin SD behavior | The SD app reopened and matched 11 bytes, removed its test file, and unmounted the image. When the filename was already taken, it refused the write and kept the original bytes. |
| Physical Wii | The exact preview packages still need a console run. The preview keeps the current IOS; it does not qualify an application-requested IOS reload. |

See the [recorded results](DEVELOPMENT_RESULTS.md#2026-12-14-wii-std-developer-preview)
and [hardware validation guide](docs/wii-hardware-validation.md).
For GameCube, other Wii services, or a different configuration, use the
[implementation inventory](docs/generated/implementation-status.md) and
[evidence summary](docs/evidence-summary.md) to check the applicable support.

### exFAT on Wii SD

The SDK has an opt-in exFAT write mount. A separate Dolphin probe wrote
6,200 bytes across multiple clusters, remounted the image, and read back the
exact bytes. It refused to overwrite an existing file and did not write to an
unmarked image. Physical Wii SD writes are not yet verified by this probe.
This is an SDK test, not a test of writes from the Homebrew Channel.
See the [guarded exFAT write probe](docs/exfat.md#guarded-exfat-sd-write-probe).

## SDK areas

- PowerPC startup, threads, synchronization, and memory
- IOS and IPC, filesystems, storage, and USB
- Controller input, graphics, audio, and networking
- ABI compatibility for software that uses libogc interfaces

Wii support is broader than GameCube support. Most runtime crates are target
only. Host tests cover repository checks, ABI data, and selected logic.

## Use the current SDK

Active WeeToolz projects follow the SDK's `main` branch rather than an
application-specific fixed SDK revision. For a local path dependency, update
a clean SDK checkout from `origin/main`. For a Cargo Git dependency, select
`branch = "main"` and refresh the SDK packages in `Cargo.lock` before
verification. Carry the refreshed lockfile into the build so all SDK crates
use the same commit.

Record the resolved SDK commit in each verification receipt. These commit
IDs identify the code that ran; they do not select the SDK for future
development. Compiler and upstream C reference requirements are separate.

## Develop and test

The preview uses Python 3, Git, Rust, Cargo, `rust-src`, and LLVM tools.
Check the compiler commit and Rust library source hash in
[the toolchain lock](rust-std/source-lock.json). The preview currently looks
up `nightly` and rejects a compiler that does not match the lock.
Installing the newest nightly is not a substitute for the match.
See [application build details](docs/wii-std-application.md) and
[project dependencies](docs/dependencies.md).

```sh
cargo check -p xtask
cargo xtask test-host
cargo xtask check-group core
cargo xtask build-probes
cargo xtask dolphin-validate --probe lwp_probe
```

Dolphin probe reports are written to `target/dolphin-validation/`.
Keep build, host, emulator, and hardware results separate.

## Where to go next

- [Documentation index](docs/README.md) and [Wii systems roadmap](docs/wii-systems-roadmap.md)
- [SDK architecture](docs/architecture.md) and [API reference](docs/api.md)
- [Verification guide](docs/verification.md) and [probe instructions](probes/README.md)
- [Contributing](CONTRIBUTING.md), [repository guidance](AGENTS.md), and
  [source licenses and notices](docs/source-licenses.md)

The project uses the public C [libogc](https://github.com/devkitPro/libogc)
project as a reference. It is an altered Rust implementation and does not
claim authorship of the original library.
