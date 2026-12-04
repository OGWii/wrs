# Aggregate probe configuration stall and diagnostic preparation

## Observed failure

The user reported that the SD aggregate probe stopped at step 5 of 7. The
saved [Wii photograph](wii-startup-photo.jpg) shows
`PRE 5/7: configuration`, IPC command `0x00000001`, and an initial polling
snapshot with control `0x00000038` and ARM message `0x135e0f40`.
The photograph SHA-256 is
`f74d56e33958b9aabdf98699e155f5abb0baa6101de8692bcb40d1e511f5cb4d`.
The installed DOL recorded by the SD update has SHA-256
`0587a7e101378c24f7146b0f572eab6f8a2d9bb4381baf508d18e50d46b92f9e`.
The current DOL on the physical card was not reread during diagnosis because
the card was no longer mounted on the Mac.

The stage marker runs before `ogc_conf::init`. That function opens, reads and
closes `/shared2/sys/SYSCONF`, then does the same for
`/title/00000001/00000002/data/setting.txt`, validates the SYSCONF header and
decrypts the settings buffer. The original display suppressed repeated IPC
events for the entire stage. Thus the visible open request and polling
snapshot do not identify the last request or its final state. The file logger
and activity indicator start after pre-main, so neither covers this stall.
The root cause of the physical failure remains unknown.

The user also reported a black screen in normal HBC-RS and requested that
both diagnostic versions be prepared for SD. This is a separate reported
failure; no HBC failure photograph or physical instruction address was
available. Do not assume both failures have the same cause.

## Baseline in Dolphin

The existing runner launched the exact installed probe DOL in Dolphin 2609a
with a private NAND copy. Both configuration files were opened, read and
closed; the boot-stage variable reached 3, meaning pre-main returned. The
overall run timed out after 35 seconds with no captured probe report. This is
startup evidence only, not a passing aggregate suite or physical reproduction.
The baseline timeout diagnostic also had a GDB register-decoding error.
See [baseline artifacts](../../../dolphin-runs/2026-12-04-aggregate-config-baseline/suite.json).

The command was run from the SDK root:

```sh
LIBOGC_DOLPHIN_DEV_DOL="$PWD/target/sd-update/ogc-system-probe.dol" \
LIBOGC_DOLPHIN_DEV_ELF="$PWD/target/xtask/custom-dol-build/powerpc-nintendo-none/release/ogc-system-probe" \
cargo xtask dolphin-validate --no-build --probe ogc_system_probe \
  --dolphin /Applications/Dolphin.app/Contents/MacOS/Dolphin \
  --timeout-seconds 35 \
  --artifact-dir docs/dolphin-runs/2026-12-04-aggregate-config-baseline
```

The runner's development-artifact override selects this normal DOL and its
matching ELF. It also supplies report arguments. The normal build has no
agent-report or development entry hooks and does not enable them from those
arguments. This run does not qualify automatic recovery. The first sandboxed
attempt aborted while querying Dolphin's version; the full command was rerun
with normal tool escalation. The source NAND was preserved.

## Diagnostic change and checks

The probe now resets IPC message suppression before each synchronous request
within configuration startup and prints each final command and return value.
Repeated polls within one request stay bounded. Other startup stages retain
their existing output limit. The IOS, CONF and IPC production paths are not
changed. The shared trace state is tested through xtask.

- The new regression failed first because the second request marker was
  hidden. Both focused tests pass after the trace change.
- `cargo test -p xtask`: 199 passed, 2 failed. The failures concern stale GX
  evidence and the existing expected probe count (46 versus 47).
- `cargo fmt --all --check` and the source/documentation diff checks passed.
  The full staged diff check reports trailing whitespace in the original
  Dolphin stderr logs. These raw logs are retained without normalization.
- Strict xtask Clippy and strict PowerPC Clippy for the probe library with
  `mounted-log` passed. The PowerPC invocation required explicit nightly
  `CARGO`, `RUSTC` and `cargo-clippy` paths because the default Cargo is stable.
- Both normal mounted-log and Dolphin-automation diagnostic DOL builds passed.
- `check-inventory` and `audit-stubs` failed on the existing stale
  `ogc-gx::set_tex_region_callback` entry at line 5903. The source-structure
  part of the audit passed. No inventory status was promoted.

The Dolphin diagnostic build uses `dolphin-automation`, without development
entry hooks. Its transcript shows all six configuration requests completing:
open/read/close, then open/read/close. The reads return `0x4000` and `0x100`
bytes, and startup reaches `PRE 7/7: complete`. The run times out later, with
no final suite summary. The runner saved 22 valid page captures, and visual
inspection of pages 1 and 2 confirms the new return lines and completed
pre-main display. Sixteen failure lines in the later general checks remain
in the result; this run does not resolve those failures. See the
[transcript](../../../dolphin-runs/2026-12-04-aggregate-config-diagnostics/ogc_system_probe/probe.log)
and [result](../../../dolphin-runs/2026-12-04-aggregate-config-diagnostics/ogc_system_probe/result.json).
This confirms the diagnostic output in Dolphin, not the physical fix.

## Prepared SD packages

The prepared packages preserve the two existing app paths:

- `apps/ogc-system-probe`: the normal mounted-log build with configuration
  request diagnostics. See [build identity](probe-diagnostic-build.json).
- `apps/hbc-rs`: the existing `startup-diagnostics` build, packaged through
  HBC-RS's `tools/package-wii.py`. See [build identity](hbc-diagnostic-build.json).
  Its release build passed with two existing unused-function warnings in
  the recovery-validation helpers. The package archive and launch metadata
  checks passed. With `startup-diagnostics` enabled, the existing diagnostic
  host tests passed 21/21. An initial run without that feature selected zero
  tests and is not counted as validation. The package supplies no report or
  recovery arguments.

The staged files are under `target/sd-diagnostics-ready/apps`. A preserved
copy is under ignored `backups/sd-diagnostics-ready-2026-12-04/apps`. The
normal probe DOL, ELF and manifest are also preserved under ignored
`backups/aggregate-config-diagnostic-2026-12-04`.

Before copying, identify the mounted card, back up the existing two app
folders, copy only the prepared files, flush writes and compare every copied
file's size and SHA-256. Keep other apps and existing logs. Rollback consists
of restoring the matching saved app files. Record the actual copy result
separately; preparation is not an SD update.

No physical rerun has been made. The prepared SD packages do not arm an
automatic recovery worker. A further physical diagnostic run still needs
the recovery qualification required by the workspace hardware procedure.
The next physical evidence must identify the last configuration request and
whether it completed; for HBC, retain the last visible diagnostic label.
