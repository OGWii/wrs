# Porting an app to Wii Rust std

This is a developer preview for the [pinned compiler](../rust-std/source-lock.json)
and [Wii target](../targets/powerpc-nintendo-none.json). Check the features
of your dependencies as well as your own code. A crate can build and still
stop the app the first time it creates a map.

## Nine checks before you port

| Area | What to check | What to do |
| --- | --- | --- |
| 1. Collections | Even an empty default `HashMap` or `HashSet` requests a seed through `RandomState`. [The first request aborts](wii-std-sync.md#entropy-decision). | Use `BTreeMap` or `BTreeSet` if your keys implement `Ord`. Check indirect uses too. |
| 2. Random bytes | A zero-length fill succeeds. A [nonempty std fill](../rust-std/overlay/std/src/sys/random/wii.rs) panics. The external `getrandom` crate selects its backend separately. | Disable optional features that need random bytes. Do not substitute a predictable seed for security or default hashing. |
| 3. Console | The [stream adapter](../rust-std/overlay/std/src/sys/stdio/wii.rs) sends stdout and stderr to the runtime. It rejects nonempty input reads. | Use a controller for input. Check that the selected output destination is available. |
| 4. Launch paths | [Environment variables](wii-std-paths-environment.md) start empty. A loader path is not guaranteed. `temp_dir()` panics if neither a nonempty `TMPDIR` nor a working directory is available. | Mount the medium first. Use an app-owned directory. Do not assume a home or temporary directory exists. |
| 5. Files | [FAT file clones](wii-std-files.md) share a cursor. A second independent open conflicts if either handle writes. The [adapter](../rust-std/overlay/std/src/sys/fs/wii.rs) does not support links. | Coordinate writes and close handles before unmounting. Test each storage medium separately. |
| 6. Networking | [Socket connections](../rust-std/overlay/std/src/sys/net/connection/wii.rs) use IPv4. A nonzero `TcpStream::connect_timeout` is unsupported. Read and write timeouts are separate. | Use IPv4 and handle connection errors explicitly. Do not treat a read timeout as a connection deadline. |
| 7. Panics | The [target](../targets/powerpc-nintendo-none.json) uses `panic=abort`. A panic stops the application. | Return `Result` for expected errors. Do not rely on `catch_unwind` or destructor cleanup after a panic. |
| 8. Process APIs | [Subprocesses and pipes](wii-std-selector-audit.md) do not provide a desktop shell or child process. | Run the operation in the app or on a worker thread. |
| 9. Data layout | The [target](../targets/powerpc-nintendo-none.json) is big-endian with 32-bit pointers and at most 32-bit atomics. | Use explicit byte order for files. Check crate features that require native 64-bit atomics. |

## Randomness for games

A repeatable shuffle is different from an unpredictable seed. The
[Letter Flip example](../examples/letter-flip/engine.rs) accepts a game
seed and uses xorshift. This is suitable for replaying the same game, not
for keys or protecting hash tables from adversarial input.

[WiiBrew](https://www.wiibrew.org/wiki/IOS/Syscalls) lists
`IOSC_GenerateRand` as an IOS syscall. [The IOS9 investigation](research/ios9-entropy-report.md)
found a hardware-assisted internal generator, not a verified physical noise
source or a supported PowerPC random-byte interface. Those are separate
questions. A future hash seed source would not automatically satisfy the
requirements for cryptographic random bytes.

## What has been tested?

- **Host and cross-compiler:** With the [preview prerequisites](wii-std-application.md#offline-developer-preview)
  and LLVM installed, run `python3 scripts/check-wii-std-collections.py`
  from the SDK root. Use `--llvm-nm PATH` if needed. The host runs the Wii
  byte adapter and ordered collection cases. The check also inspects four
  PowerPC objects for references to hash seeding and random bytes. It does
  not run PowerPC code or prove the behavior of every dependency.
- **Dolphin:** [The preview run](../DEVELOPMENT_RESULTS.md#2026-12-14-wii-std-developer-preview)
  exercised app launch and return. Its SD fixture does not certify real media.
- **Physical Wii:** In the [earlier RVL-001 ledger](wii-std-hardware-test-ledger.md),
  the combined run recorded 405 passes and 8 failures, including four USB FAT
  failures. A separate network-focused run recorded 130 passes and no failures.
  It did not retest USB FAT. Neither run verifies a new app build.

For a new hardware result, record the console model, IOS version, exact DOL
SHA-256, launch method and medium. Record what the app did and whether the
loader returned and accepted input. Use disposable test media for writes.
