# Wii std application acceptance

Application acceptance depends on the services that an application uses.
A successful build does not establish acceptance on a real Wii. The tracked
examples do not select a first std conversion candidate at this time.

The allocator, scheduler, drivers, and `ogc-std-runtime` remain `no_std`.
Applications can use the prepared Wii std compiler when their required
contracts and dependencies have passed the applicable checks.

## Offline developer preview

Use a Git checkout of this SDK and Python 3.9 or later. Put the new app
and output in **new sibling directories** outside any other checkout.
The commands do not install a toolchain, fetch dependencies or access a Wii.
The host needs Git, Cargo, rustup, the nightly selected by the
[source lock](../rust-std/source-lock.json), matching rust-src and the
Cargo caches used by xtask, the Wii sysroot and the locked example.
Verify the exact compiler commit with `rustup run nightly rustc -Vv`.
The distribution observed for this lock was dated 2026-10-06, not the
compiler commit date 2026-10-05.

```sh
python3 scripts/wii-std-package.py doctor
python3 scripts/wii-std-package.py new "../My Wii app"
python3 scripts/wii-std-package.py package "../My Wii app" "../First package"
python3 scripts/wii-std-package.py verify "../First package"
```

Doctor checks the compiler, library source and locked example metadata.
It does not prove that the full build cache is present. If the build reports
an offline dependency error, supply the missing cache before retrying.
Edit the new app's `src/main.rs`. Its manifest has relative paths to the
selected SDK. Keep that relationship when moving it. Build again into a
fresh output. The helper never replaces an existing destination.

Copy **only** `apps/hello-wii/` to the HBC apps folder. It contains
`boot.dol` and `meta.xml`. The metadata requests `<no_ios_reload/>` so the app
starts with the current IOS. It does not request AHB access. Keep
`build.manifest.json` and `package.json`
locally: the build record contains paths from the build computer. Verification
compares those recorded hashes with the packaged bytes, not a signature,
execution result or HBC return check. Remapping reduces embedded local paths;
it does not guarantee identical binaries. Use `--sd` with `package` only
for the [disposable SD test](../examples/hello-wii/README.md).

### Standalone identity limits

- `build-wii-std-app` accepts an explicit non-Git manifest for a locked
  one-package, one-binary workspace with `src/main.rs`. Use the generated
  template. No local build scripts, extra modules, other local dependencies
  outside this SDK, or app-specific Cargo configuration. Select a real
  manifest and regular files, not links. This is a trusted-source build,
  not a sandbox. A parent repository must track a nested app manifest.
- Non-Git builds use locked, offline Cargo resolution. The package command
  also selects `--frozen` for Git apps to enforce the same starter limits.
  Ordinary Git builds retain their existing resolution behavior.
- The content digest is SHA-256 over `wii-std-app-v1`, a zero byte, then
  each of `Cargo.toml`, `Cargo.lock`, `src/main.rs` in that order. For each
  file append its UTF-8 name, a zero byte and the lowercase hex SHA-256 of
  the file bytes. The `content-sha256:` prefix is not a commit. No directory
  scan includes build outputs or unrelated application files.
- The build manifest records source and SDK identity separately. For the
  locked starter it also records app manifest and lockfile hashes, target,
  linker and sysroot identities, Cargo selections and artifacts, ELF and
  DOL hashes. Preserve the raw manifest before discarding build outputs.
  Do not treat a content identity as proof of an SDK Git commit.

## Build an independent application

Use an explicit manifest to build a crate outside the library workspace:

```sh
cargo xtask build-dol my-app --bin my-app --manifest-path /path/to/my-app/Cargo.toml
cargo xtask build-wii-std-app my-app --bin my-app --manifest-path /path/to/my-app/Cargo.toml
```

Both commands use the shared compiler preparation and DOL conversion path.
The manifest selects the application's dependencies and features. The std
command uses the pinned, prepared Wii standard library. Each command writes
a DOL and a manifest with the artifact hash and build selection.

When you supply `--manifest-path`, the command builds in a new, empty
directory. This prevents reuse of another checkout's code. The command
removes its temporary Cargo files when it finishes. Use `elf_path` in the
output manifest for debugging. The SDK keeps one generated ELF per DOL
destination and build mode under `target/xtask/<mode>/external-elf/`.
A new build for that destination replaces the previous symbols. Use
different output names for simultaneous builds. Save any required evidence
outside `target` before a rebuild or cleanup. When you discard the DOL,
you can also remove its generated ELF. Builds without `--manifest-path`
use the existing workspace locations.

## Required review

Review the application's actual source and resolved dependency graph. Record
its startup and return path, allocator ownership, panic diagnostics, TLS,
synchronization, input, storage, clocks, network, and entropy requirements.
Test the services that it uses through their production APIs on a real Wii.
Record the console model, DOL hash, test results, and open failures.

On Wii, even an empty `HashMap::new()` or `HashSet::new()` constructs
`RandomState`. Its first seed request on a thread panics and aborts the app.
Use `BTreeMap` or `BTreeSet` when the keys implement `Ord`. Check transitive
dependencies too: a successful build does not test their initialization paths.

An empty `SystemRng` fill needs no entropy. A nonempty fill panics; it does not
return a recoverable error. The external `getrandom` crate selects its backend
independently of std. A deterministic test hasher or game PRNG cannot provide
an unpredictable seed. See the [entropy decision](wii-std-sync.md#entropy-decision).

See the [readiness checklist](wii-std-checklist.md),
[service probes](wii-std-service-probes.md), and
[combined hardware probe](wii-std-readiness-probe.md) for the current evidence
and remaining acceptance work. The full API verification backlog is separate
from an application's required service gates.
