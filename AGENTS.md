# SDK development

Follow the workspace `AGENTS.md`, including its
Real Implementation Policy and
Firmware Safety Policy requirements,
`ORGANIZATION.md`, and the
`../../docs/DEVELOPMENT_STANDARD.md`. Write procedures
in ASD-STE100 Simplified Technical English and keep code DRY.

Read and follow the workspace `../../docs/DEVELOPER.md` before
Wii capture, Wiiload, recovery, or physical diagnostics. If that guide is
unavailable, stop physical work until you have obtained it. Component
examples do not waive its requirements.

## Parity evidence and task hygiene

- Start each parity task with `git status` and the existing API, source-review,
  and hardware ledgers. Do not use a remembered audit count as current data.
- Before creating a probe expectation, check the pinned C behavior and the
  exact fixture contents. Verify fixture size and hash against signed metadata
  when the test depends on a NAND or title image.
- For host differential checks, use the repository's existing
  differential harness with real reference inputs. If required inputs are
  absent, record the exact gap and keep parity open. Do not invent fixture
  contents or treat a synthetic fixture as reference signing evidence.
- Record the named behavior that ran, exact result, run identity, and evidence
  limit. Keep compile, host, Dolphin, and physical Wii results distinct. A
  successful process exit does not replace the probe's own result.
- Check required fixture paths and environment variables before running the
  full command. After fixing a missing prerequisite, rerun the full command.
- Reuse the existing xtask, probe support, Dolphin runner, and hardware runner.
  Keep durable results in their existing evidence folders. Delete task-owned
  temporary files after confirming the saved result.
- Before commit, inspect `git diff --check`, the full task diff, and the exact
  validation output. Stage only verified task files. Keep unverified work open.
- Before approving a re-review, establish that the reviewer and implementer
  are different. Use the task handoff, review record, or commit attribution.
  A generic Git author alone is insufficient. Keep the review open if the
  available records do not establish independence.
- Never approve or mark reviewed a change that you implemented. Make an
  independent review handoff in `config/static-review-scope.csv`.

Do not add user-specific or machine-specific file paths to source code,
tests, scripts, or build configuration. Read external paths from environment
variables or command-line arguments. Build internal paths from the repository
root, a system temporary directory, or another portable base path.

## Compare C and Rust

Run matched host tests if the C reference and Rust production path can run
on the host. Reuse the repository's test harness and use the same inputs for
both runs. Record the revisions, inputs, and result in the parity ledger.
If the contract depends on PowerPC or Wii devices, use the Dolphin runner
when supported. Record missing inputs or untested behavior as open.

The C tree is a test reference. The production build must use the Rust
implementation and must not depend on libogc C symbols at link time.

## Run DOL files in Dolphin

This repository has a Dolphin runner for testing Wii DOL probes. Use it when a task needs DOL runtime validation; do not stop after building a DOL if Dolphin is available.

PowerPC runtime tests use Wii DOL probes in Dolphin. When you review or
verify PowerPC tests, inspect the relevant probe and its checks before you
conclude that a test is not executed. Host test selection does not describe
Dolphin probe coverage. Match the probe checks to the behavior under review;
do not assume that a probe covers every target-only unit test. A target
`cargo check --tests` only compiles test code and does not run a probe.

- Run the registered probe suite with `cargo xtask dolphin-validate`. It builds the probe DOLs, starts Dolphin, checks the probe results, and writes a report under `target/dolphin-validation/`.
- Run one probe with `cargo xtask dolphin-validate --probe <probe_name>`. Add `--no-build` only when the current DOL is already built. Use `--dolphin PATH` if Dolphin is not at its default application path, and `--artifact-dir PATH` to choose where reports go.
- Build or refresh the probe DOLs without running them with `cargo xtask build-dolphin-probes`.
- For the Wii std thread probe, `scripts/run-wii-std-thread-dolphin.command` builds and launches it in Dolphin. Read the final PASS/FAIL summary; a clean Dolphin exit alone does not mean that the probe passed.

Report whether the DOL ran, its probe result, and the artifact/report path. Dolphin validation does not replace real-Wii hardware validation when the behavior depends on physical hardware.

## Build and report Wii probes

Build report-enabled probes with `cargo xtask build-agent-probes`. The DOLs
are under `target/xtask/probes-agent/`. For new probes, use the report
patterns in `probes/ogc-system-probe/src/probe_support.rs`. Test production
APIs and observable results. Keep the run ID, DOL SHA-256, saved report, and
untested hardware limits.

Use the `DEVELOPER.md` for readiness,
recovery, and Terminal launch. It is the source of the current network
settings, run output directory, and shared launcher procedure. Read the
`Tools/Wiiload-rs/README.md` before changing
the report workflow. See [SDK hardware validation](docs/wii-hardware-validation.md)
and the [probe guide](probes/README.md) for SDK evidence requirements.
