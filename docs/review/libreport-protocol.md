# Report Protocol Review

Date: 2026-11-27

Status: needs re-review. The shared protocol source and its development runtime
consumer boundary have been reviewed. Live transport and independent review
remain open.

## Scope and reference

- `crates/core/ogc-report-protocol/src/lib.rs` (all production definitions).
- `crates/core/ogc-system-sys/src/dev.rs` (argument handling, log capture,
  snapshot and report writer call sites).
- `probes/ogc-system-probe/src/probe_support.rs` (separate WIP1/WIR2 writers,
  inspected as a second in-tree wire format reference).

No direct C counterpart was identified in the pinned libogc reference. This
is an additional Rust contract, not a C ABI parity claim. The independent
host receiver is not in this checkout. HBC startup diagnostics have their own
argument and address policies.

## Source coverage

| Definition | Contract and review |
| --- | --- |
| `Identity`, `parse` | Requires endpoint, run ID, 64 ASCII hex build bytes and positive recovery deadline; rejects duplicate known options. Run ID is 1–64 ASCII alphanumeric, hyphen, underscore or period bytes, with zero-filled remainder. Unknown options are ignored. Runtime publishes a parsed identity before worker creation. |
| `parse_report_endpoint` | Four IPv4 octets and nonzero `u16` port. Address policy is separate: `parse` rejects first octet zero or at least 224. The parser does not claim full network reachability or canonical address validation. |
| `parse_recovery_deadline` | Inclusive 2,000 to 2,147,483,647 millisecond interval. |
| `ProgressHeader::encode`, `progress_header` | 24 bytes, WIP1 version 1, big-endian sequence, stage, two identity lengths and text length. Bit 0 is truncation; development helper sets stage and flags to zero. The separate probe path supports identity-unavailable bit 1. The helper is used only with a parsed identity and a bounded log delta or heartbeat. |
| `final_header` | 156 bytes, WIR2 version 2, bit 0 for truncation, 32-bit text length, zero framebuffer length and dimensions, 36-byte performance section, run/build fields at offsets 28 and 92. Matches the separate probe layout for the supported no-framebuffer subset. |
| `write_final_report` | Writes exactly header, log, loss counters, status summary and zero performance bytes; propagates first callback error without further writes. Application status, log loss or contention produce a failure summary. Contention alone does not set truncation bit 0. |
| `append`, `append_decimal` | Private fixed-size formatting path. At most two 20-digit counters plus fixed text and newline fit in the 128-byte tail on host and PowerPC; the 20-byte digits array covers all supported `usize` values. |
| `LogBuffer`, `new`, `Default`, `fmt::Write::write_str` | Allocation-free byte buffer, capacity-bound copies, saturating lost-byte count; truncation may split UTF-8. Runtime locks before capture or snapshot and uses the resulting bounded length. |

Direct construction of public `Identity` and `LogBuffer` fields must preserve
parser and length invariants. Raw header helpers require lengths that fit
in the wire fields. These preconditions are now documented rather than
changing signatures or wire behavior. The inspected development call sites
use a validated identity and a 16 KiB bounded log. The generic report writer
requires its callback to write the full supplied slice or return an error;
`dev.rs` uses its production `write_all` loop. This inspection does not prove
socket delivery or worker scheduling and does not certify the whole runtime.

## Verification

- Host: 14/14 tests pass (10 prior tests plus four expanded boundary tests).
  New cases cover 64-byte run IDs, invalid ASCII/Unicode fields, missing
  fields, maximum deadline and port, all-ones wire lengths, nonoverlapping
  identity fields, maximum loss counters, full log length, contention-only
  flags, zero-capacity logging, UTF-8 byte truncation and saturated loss.
- PowerPC: production protocol crate compiles with the Wii target.
- PowerPC: `ogc-system-sys` compiles with `ogc_dev` selected, including the
  production report protocol consumer.
- See [host tests](evidence/report-protocol-20261127/host-tests.txt),
  [target check](evidence/report-protocol-20261127/powerpc-check.txt), and
  [development consumer check](evidence/report-protocol-20261127/dev-consumer-check.txt).

## Open work

- Independently review these contracts against the host receiver and inspect
  application-specific callers outside this checkout.
- Execute live development worker report delivery, partial writes, timeout,
  recovery and failure paths. The target checks are compilation evidence,
  not a Dolphin or physical network run. Physical Wii verification is pending.
- Preserve source and test scope separately from transport acceptance. No
  production behavior change was necessary in this review.

## Independent re-review — 2026-11-28

Reviewer: `thread-current/root`. Reviewed Rust source revision
`2ba55502feb6d72bb0c03e6fce2516660ed3e966`; claim commit:
`866f0202`. The report protocol implementation commit
`9af02f1963824f82d52c9048d915b2e089c89631` is attributed to
`notOrrytrout <205055850+notOrrytrout@users.noreply.github.com>`, which is
different from this reviewer. The pinned C libogc revision is
`7d4b8b3e7b845516f0cc2a85274879ddd8cbf142`; it has no direct report-protocol
counterpart. This review checks the Rust-only wire contract and its normal
in-tree development-runtime entry points. It does not claim C parity for this
added contract.

Verified the full shared source, README contract, `ogc-system-sys` argument
parser and report worker call sites, and the separate probe writer's stated
WIP1/WIR2 layout. The report writer emits header, log, generated tail, summary,
and performance bytes in order, and stops on the first callback error. The
runtime callback uses `write_all`, which handles partial socket writes and
returns transport errors. The log lock protects mutable log access; the
identity is written before worker creation and then read as immutable shared
state. Header widths and documented preconditions match the implementation.
Public field construction can violate those preconditions; this is documented
and not an unsafe memory access path under valid use.

No confirmed source-level defect was found. No C behavior applies to this
Rust-only addition. Host verification run for this review:
`cargo test -p ogc-report-protocol` — 14 passed, 0 failed; doc tests passed.
The saved 2026-11-27 PowerPC production and `ogc_dev` consumer checks are
compilation evidence only. This review did not run Dolphin or a live receiver.

Open: independently compare with the external host receiver and its
application-specific callers; test live report delivery, partial writes,
timeout, recovery, and failure behavior. Physical Wii network behavior also
remains pending. Keep the crate `review_incomplete` until those required
contract comparisons are available. The HBC Reborn checkout at
`90025e8fe503795f5246392e044e010527879cc6` has unrelated local edits; it was
not needed for this protocol source review and was left unchanged.

## Later Dolphin delivery evidence

The [2026-11-28 development report](../hardware-evidence/2026-11-28-dev-report.md)
records normal and watchdog report delivery through the production Wiiload
receiver in Dolphin, plus invalid and partial acknowledgments, a stalled finish,
and a disconnected receiver. These results narrow the live transport gap;
they do not establish physical Wii delivery or a full independent receiver
contract review. Keep the package `review_incomplete`.

## 2026-11-29 independent host receiver comparison

Compared this protocol at `3c0b7dfc` with the independent HBC host receiver at
[`hbc-rs` commit `4438f8c4`](https://github.com/WeeToolz/hbc-rs/tree/4438f8c4eb4fcd1d50d2d130c1d06a10640e274e/tools).
The compared files are `tools/dev_report_receiver.py` and
`tools/test_dev_report_receiver.py` in that checkout. Its tracked files were
clean at that revision; the sibling worktree contained unrelated untracked
evidence.

The WIP1 receiver reads the 20 bytes after the magic as big-endian version,
flags, sequence, stage, run length, build length, and text length. It bounds
the run to 64 bytes, requires a 64-byte build, and bounds text to 32,768 bytes.
These fields and payload order match `ProgressHeader::encode` and
`progress_header`. The final WIR2 reader checks version 2, the declared text
bound, zero reserved/framebuffer fields, and the 36-byte statistics section.
It then reads 64-byte run and build fields, text, and statistics. Those offsets
and lengths match `final_header` and `write_final_report`. The receiver loops
on short socket reads. The runtime loops on short sends and accepts the four
acknowledgment bytes across multiple receives. Its acknowledgment value is
`WIA1`, as defined by `FINAL_REPORT_ACK`.

One receiver assertion is stricter than the protocol. When it expects an
acknowledgment, it requires flags to equal `8`. Rust sets bit 3 for an
acknowledgment request and bit 0 when the log is truncated, so a valid report
with both conditions has flags `9`. The receiver's log-overflow case separately
requires flags `1`. The saved Dolphin scenarios cover acknowledgment and log
overflow as separate cases; they do not cover both together. This is a gap in
the host receiver's acceptance check and test coverage, not evidence of a
production wire-format defect. The receiver should test the two flag bits
independently and add the combined case before this comparison is closed.

This comparison covers the bounded host acceptance receiver. It does not prove
physical Wii delivery. The earlier capture timeout also remains unexplained.
Keep `ogc-report-protocol` `review_incomplete` until the combined flag case is
covered and physical Wii delivery is recorded.

## 2026-12-02 host receiver follow-up

The HBC test receiver in `hbc-rs` commit `1e1057d` checks the acknowledgment
and truncation bits separately. Its host regression feeds an independently
encoded WIR2 report with flags `9` through short reads, checks that it preserves
the failure summary, and observes the exact `WIA1` response. It also checks that
either missing bit prevents the acknowledgment in this scenario. All eight
receiver unit tests passed. Physical Wii delivery remains open.
