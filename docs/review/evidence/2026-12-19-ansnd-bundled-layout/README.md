# ANSND bundled DSP layout

Pinned C libansnd `2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7`
uses the physical address and length of its linked mixer, a static
8,192-byte work buffer and two 960-byte output banks
(`src/ansndlib.c:228–234,320–334,671–676`). Buffer initialization,
cache maintenance and submission are separate (`:819–829`).
C has no corresponding public API for validating caller-owned
buffers.

Rust `Layout::bundled` binds the SDK's 32-byte-aligned mixer.
The caller supplies physical work and bank addresses. Rust checks
alignment, nonzero starts, address limits, checked ranges and
overlap including with the program. Wii policy permits MEM1 and
MEM2; GameCube policy permits MEM1 only. Adjacent ranges and an
exclusive end equal to the RAM limit are allowed. A detached layout
does not access the supplied ranges, establish ownership, flush
caches or start the scheduler.

After removing the added attribution line and trimming trailing
spaces and tabs, the C and Rust mixer assembly sources compare
equal. The upstream header export previously recorded in the
[ANSND README](../../../../crates/media/ansnd/README.md) has 1,160
instruction bytes and 24 zero padding bytes. Its padded SHA-256
is `28bdcc1abb9083df745187ad9beac5e1e4823e628d8a2a6590a823f0d442823b`.
The local gcdsptool 1.0.6 rejects the pinned source at
`subp'lsn` (line 432), so this batch uses the recorded upstream
digest rather than claiming a fresh upstream assembly.

## Wii Dolphin

The [standalone probe](../../../../probes/ansnd-bundled-layout/src/main.rs)
passed all 24 guest fields, and the [verifier](../../../../probes/ansnd-bundled-layout/verify.py)
read the 1,184 resident bytes and checked the full upstream digest
and the 24 padding bytes. The physical code mapping and real work
and bank addresses matched independently derived values. The test
also covers zero addresses, misalignment, overlaps including with
the mixer, a gap, arithmetic wrapping, crossing RAM boundaries
and exact Wii MEM2 endpoints. It did not access synthetic buffers
or start the DSP or audio interface.

Use the normal build:
`cargo xtask build-dol ansnd-bundled-layout --bin ansnd-bundled-layout --manifest-path probes/ansnd-bundled-layout/Cargo.toml --no-dev --output "$WORK/probe.dol"`.
Supply the matching ELF and DOL to the verifier with a new
private run directory. Wii fixture DOL SHA-256:
`4cd9bf46cab90c608724a092c5075e89d345c1133e55148c70b876319b85f741`.

## GameCube Dolphin

The separate GameCube probe passed 18 groups of checks and
reported 24 guest fields. It verified the aligned MEM1 mapping,
full mixer digest, the zero pad, and the instructions at both
entry vectors. It rejected the MEM2 addresses and each invalid
alignment, overlap, crossing and overflow control while allowing
an exact MEM1 end. A detached descriptor was used to observe
the bound program and work addresses and vectors; no task was
attached or run by this fixture.

Copy the [manifest](gamecube.Cargo.toml) to
`probes/ansnd-bundled-gc/Cargo.toml` and the [source](gamecube.rs)
to its `src/main.rs` in a disposable checkout. Use the
[GameCube build flags](../2026-12-19-aesnd-metrics/README.md#gamecube-dolphin)
and the [private verifier](verify-gamecube.py), with the matching
ELF and DOL and HBC debugger support at
`79223e6dc9f9de996d68ba7981c7cd737e11db23`.
GameCube fixture DOL SHA-256:
`932fc6ca8451dc6caa74e022b915995fd76bd99ca075ef4a8c7d7d2a8cb4385a`.

No production mixer, scheduler, or layout code changed. Neither run
qualifies physical DMA, cache coherency, or scheduler execution.
