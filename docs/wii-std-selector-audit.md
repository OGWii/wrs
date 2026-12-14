# Wii std platform selector audit

Updated: 2026-12-14. Target: `targets/powerpc-nintendo-none.json`, pinned std
source from `rust-std/source-lock.json`.

## Target cfg

The target is PowerPC, Nintendo, `os=none`, `env=eabi`, big endian, and 32-bit.
`rustc --print cfg` reports no `target_family` and no native
`target_thread_local`. The `gamecube` cfg is absent in the Wii build. Therefore
selectors that use a Unix family condition do not select Unix on this target;
fallback arms must be reviewed as actual platform behavior.

## Selected production backends

| std area | selected source | audit result |
| --- | --- | --- |
| allocation | `sys/alloc/wii.rs` | Wii allocator adapter; existing production allocator is used. |
| arguments | `sys/args/wii.rs` | Wii startup argument provider. |
| OS PAL | `sys/pal/wii/` | Wii LWP, TLS, timebase, process exit, and system interfaces. |
| thread | `sys/thread/wii.rs` | Wii thread adapter backed by LWP. |
| thread-local storage | `sys/thread_local/os.rs` | Generic key-based storage backed by the Wii PAL; not native compiler TLS. |
| synchronization | `sys/sync/{futex,mutex,condvar,once,rwlock}/wii.rs` | Wii selectors use the pinned futex logic and LWP wait/wake transport. |
| clock | `sys/time/wii.rs` | Checked Wii monotonic and RTC-backed wall clock adapters. |
| random | `sys/random/wii.rs` | Empty fills succeed. Nonempty fills and default hash seeding panic and abort the app; no recoverable error is returned. |
| I/O errors | `sys/io/error/wii.rs` | Wii/Newlib error translation. |
| standard streams | `sys/stdio/wii.rs` | Nonempty input reads return Unsupported. Output writes and flushes call the runtime provider and propagate errors. |
| TCP/UDP and DNS | `sys/net/connection/wii.rs` | IPv4 IOS socket service, owned DNS results, shared clones, real poll-based I/O deadlines. `connect_timeout` and unavailable option queries return Unsupported. |

## Remaining selector behavior

These selections are deliberate limits or open contracts. They do not claim
that the corresponding std facilities are complete.

| std area | selected source | behavior and remaining work |
| --- | --- | --- |
| environment | `sys/env/wii.rs` | App-local variables start empty. Lookup, iteration and mutation use the local environment, not inherited IOS settings. |
| filesystem | `sys/fs/wii.rs` | The adapter provides mounted file and directory operations, rename, copy, canonicalization and recursive removal. Links are unsupported. See [file limits](wii-std-files.md). |
| paths | `sys/paths/wii.rs` | The loader argument and mounted directories determine available paths. Path lists use a semicolon. See [paths and environment](wii-std-paths-environment.md). |
| path syntax | `sys/path/wii.rs` | A mount prefix and root make a path absolute. Relative paths require a current directory. The FAT provider receives an absolute mounted path. |
| child processes | `sys/process/unsupported.rs` | Child process creation and status operations are unsupported. Process exit uses the Wii PAL and has a separate cleanup/arbitration contract. |
| pipes | `sys/pipe/unsupported.rs` | Pipe creation returns Unsupported. |
| terminal detection | `sys/io/is_terminal/unsupported.rs` | Reports `false`; the bool API cannot return an unsupported error. No Wii terminal contract is established. |
| host name | `sys/net/hostname/unsupported.rs` | Host-name lookup returns Unsupported. DNS address lookup is implemented in the network connection backend. |
| raw OS descriptors | `sys/fd/mod.rs` empty fallback | Unix raw-fd APIs are not selected for this target. |
| OS string storage | `sys/os_str/bytes.rs` | Byte representation is selected. Its compatibility with all Wii path and environment encodings remains open. |
| backtrace | `sys/backtrace.rs` | Backtrace default is disabled; panic strategy is abort. No useful hardware backtrace output is claimed. |
| OS constants | `sys/env_consts.rs` | The Wii [target patch](../rust-std/patches/0010-wii-platform-constants.diff) sets OS to `none`, family to the empty string and executable suffix to `.dol`. |

The Rust std source contains additional selectors for Unix-only kernel copy,
personality, file-descriptor, and platform-specific math paths. With this
target's cfg, their Unix arms are not selected; the empty/no-unwind or generic
Rust implementation is selected. Their DOL link is covered by the current std
probe build, but platform behavior beyond the rows above is not accepted by
that link result.

## Audit result

The source selector review is complete for this pinned target. The audit found
and removed a false-success standard-stream fallback by selecting
`sys/stdio/wii.rs`. The file increment replaces the generic Unix path fallback with a Wii mount
parser and selects a typed FAT file adapter. Network and DNS source adapters
are also selected directly for Wii. See [common porting limits](wii-std-compatibility.md) for current
restrictions and the scope of hardware evidence.

Source preparation and std compilation passed with `python3
scripts/check-wii-std.py --offline`. The std probe DOL build and link passed with
`cargo xtask build-wii-std-probe`. Neither result is Wii hardware execution.
