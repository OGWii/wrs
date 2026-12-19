# Evidence and open work

This page is a starting point for contributors. Detailed records remain in the
linked ledgers. Results apply to the recorded build and test scope; rerun a
check before making a claim about a later change.

| Evidence | What it establishes | Current limit |
| --- | --- | --- |
| [API verification plan](api-verification-plan.md) | Work order and package scope for open API evidence | Counts are a dated baseline; check the inventory for current status. |
| [API inventory](generated/implementation-status.md) | Tracked public APIs and their evidence classifications | An evidence reference does not prove the API behaves correctly. The completeness audit has open entries. |
| [Source review ledger](../config/static-review-scope.csv) | Review status and outstanding parity work by component | A reviewed scope does not establish hardware behavior. Run `cargo xtask review-status` for current counts. |
| [Hardware register](hardware-api-validation.csv) | Probe scope, run identity, and recorded Wii results | See the [physical Wii results and open cases](wii-hardware-validation.md#physical-wii-results-on-2026-12-16). The register audit checks record consistency only. |
| [Dolphin results](../DEVELOPMENT_RESULTS.md) | Target execution for the checks in each probe | Check the recorded build, probe source, and report. Physical Wii acceptance needs a separate run. |
| [Wii std checklist](wii-std-checklist.md) | Work and evidence for the standard library backend | Service and hardware acceptance remain incomplete. |

See [audio fixes and parity exceptions](review/libaesnd.md#audio-fixes-and-parity-exceptions)
for the distinction between an upstream defect, a Rust parity fix, and a
Rust-only safety change.

The separate [hbc-rs application](https://github.com/WeeToolz/hbc-rs) uses
libogc-rs and has recorded Dolphin runs for pointer input, app sorting, network
settings, and receiver return. These results cover the recorded builds only;
they do not validate every API or real-Wii behavior. HBC controller input has
separate limits: an input acknowledgement does not prove that the requested
screen action completed. See the [HBC input notes](https://github.com/WeeToolz/hbc-rs/blob/ce3ebb1656903ee79b9f956c83b766cf2d7b985c/docs/network-controller-input.md).

The [implementation status](implementation-status.md) records open API and
parity work, including USB FAT persistence evidence and Wii std entropy
support. These are collaboration tasks, not public-sharing gates.

An isolated clean source archive passed `cargo xtask test-host` with the
external MP3 fixtures and `cargo xtask check-all-runtime` for 83 Wii runtime
packages on 2026-10-28. The host suite includes 109 vendored decoder tests.
These results cover host tests and target compilation only.

An earlier PowerPC `libmad_probe` run in Dolphin reported 6 passes and 4
failures: full-rate and half-rate PCM checksums, VI retrace timing, and probe
logging. The run used DOL SHA-256
`c349deb295e254acf181b38df185712e661aed33c43fbe1211b66c33269f8187`; its
local, untracked report is `target/dolphin-validation/1793219409-ca7e49690f3c/suite.json`.
The checksum mismatch used host-profile values in the PowerPC probe. The
VI-timing and logging failures came from the earlier direct logger setup. A
later run with the shared probe initializer and PowerPC-profile hashes passed
11 checks in Dolphin 2609a. Its report is
[`2026-11-02-mad-ppc-profile-final`](dolphin-runs/2026-11-02-mad-ppc-profile-final/suite.json),
and its DOL SHA-256 is
`6353a1b9cb993e1d1547cbea98b8037358a4d6bd4fb4015e51a8fed294201c41`.
These runs do not establish real-Wii behavior.

Use the [generated inventory](generated/implementation-status.md) for current
API counts. Use the [hardware register](hardware-api-validation.csv) for
physical test results. The [2026-11-19 Dolphin results](../DEVELOPMENT_RESULTS.md#2026-11-19-dolphin-api-evidence)
record which checks passed on the emulator and list open cases.

The [Dolphin run records](../DEVELOPMENT_RESULTS.md) include the 30-probe
baseline and later arena, card metadata, and Bluetooth packet checks. The
baseline had seven non-passing probes. The focused checks do not establish
physical Wii, card persistence, or Bluetooth transport behavior.

The [review directory](review/) contains component-level findings. The
[review workflow](review/REVIEW-WORKFLOW.md) explains how to compare a component
against its C reference. The C source is a separate checkout and its path in
older records describes the original development environment. The
[hardware evidence directory](hardware-evidence/) holds selected saved run
records; some historical notes refer to local artifacts that are not included.

The public Git history was consolidated for this repository. Older commit IDs
in historical records identify the original development history and may not
resolve in this checkout. Use the recorded DOL hashes, run IDs, dates, and
source references to interpret those records. The original history archive is
held outside this repository.
