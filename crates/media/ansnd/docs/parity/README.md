# ANSND parity history

Migrated from the local libansnd-rs tracker. The checked-in historical notes refer to retired scratch receipts and old commit paths; they are not current verification. The tracker CSVs are retained in their original state as a baseline. Use the WRS crate README for current build and runtime scope.

# libansnd-rs

This workspace tracks Wii and GameCube audio parity. The altered Rust port is in libogc-rs/crates/media/ansnd.
Use the shared WeeToolz verification tool with `wt resume libansnd-rs`.

The reference is [libansnd](https://github.com/ExtremsCorner/libansnd/tree/2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7)
at `2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7`. See the upstream LICENSE.md for the zlib license.
Keep the reference in C-sources/libansnd. Use libogc-rs for shared SDK functions.

The API inventory covers public functions. The contracts also cover internal playback.
The value `unimplemented` in rust_ref means that no Rust path exists yet.

## Reference and first SDK batch

Original contributors include James Sawyer, Extrems and Oaisus. The SDK crate
retains the original license. See Reports/verification/ansnd-static-2143d0b.md
for the static reference review of all 29 contracts. Independent Rust review is open.

SDK revision `d1e8317f40bb5aa383c4655f95ad112ebedf57d4` passed five host unit tests
and built as a library for Wii and GameCube. The local logs are under OGWii/tmp
in weetoolz-check-ffk3sp_7, weetoolz-check-zahcttxy and weetoolz-check-md8tjd9a,
respectively. Run `cargo test --offline -p ansnd --lib` in the SDK to repeat the tests.
These checks cover parts of the contracts. Full contract checks remain open.
The SDK crate README describes the safety changes. Physical address validation,
stream refill, DSP consumption, callbacks and hardware timing remain open.

## PCM address preparation

SDK revision `eb512cfebc99ac60f7e43786d2934716e5c454bf` adds checked PCM address fields in
`crates/media/ansnd/src/dsp.rs`. Seven host tests passed. Wii and GameCube
library builds passed. Local OGWii/tmp log directories in that order are
weetoolz-check-8hmmeijv, weetoolz-check-ykoaxtcp and weetoolz-check-r5udy2u4.
Physical allocation ownership and DSP playback remain unverified.

## Codec fields and ADPCM boundaries

SDK revision `c11c75d251b19bd2bb9410a0b233d3e9411ee5de` adds PCM format and gain, ADPCM coefficients,
histories and checked nibble addresses. The pinned C source at ansndlib.c
lines 89 and 1089 converts a count of 14 to nibble 18. Rust uses nibble 15
for the final sample. Verify accelerator behavior before accepting this difference.
Eight host tests and Wii and GameCube library builds passed. Local OGWii/tmp
log directories in order are weetoolz-check-mt8uzgbj, weetoolz-check-shu1cvxf
and weetoolz-check-d4t62f2j.

## Initial DSP voice controls

SDK revision `e0e538a6874d65f22e1ecd4eaa2b829ba1ad9966` sets initial gain, flags, frequency and resampling
fields. Eleven host tests and both PowerPC library builds passed. Local
OGWii/tmp logs for host, Wii and GameCube are in weetoolz-check-p6doxb1u,
weetoolz-check-2bspuf24 and weetoolz-check-s2ip8azq. Live updates and
DSP output comparisons remain open.

## Sample history updates

SDK revision `80d65f30f26bd01820df012be1740fcfce43cc70` preserves the newest samples in update_mix.
Compare ansndlib.c lines 372–415 with dspmixer.s lines 490–506 and 574–576.
The host test covers 1690 combinations of cursor and old and new ring sizes.
The difference remains provisional until DSP testing. All 15 host tests and
both PowerPC library builds passed. Local OGWii/tmp log directories for host,
Wii and GameCube are weetoolz-check-28mailfb, weetoolz-check-_ucdd8xl and
weetoolz-check-wfdctnsy.

## Voice cycle and playback delay

SDK revision `f4382b32ec20ea87bd3778a747201570e0bc0442` handles one released voice image per call.
C lines 419–442 and 692–724 can advance delay twice in one request.
Rust advances once. Confirm first sample timing before classifying the change.
All 18 host tests and both PowerPC builds passed. OGWii/tmp log directories
for host, Wii and GameCube are weetoolz-check-2e9u0qi7, weetoolz-check-2c10uwhe
and weetoolz-check-cgbl8bd7. Interrupt handling remains open.

## Streaming descriptors

SDK revision `1ef4ce0b3cbea95be99ef0dcf8ecf1ad9757f184` validates refills and queues one pending chunk.
Host checks simulate DSP consumption by clearing the two start words.
All 21 host tests and both PowerPC builds passed. OGWii/tmp log directories
for host, Wii and GameCube are weetoolz-check-e8ietnba, weetoolz-check-2i1sdiy6
and weetoolz-check-s3j6ntq1. DMA ownership remains unverified.

## Task protocol

SDK revision `a61bb08dc09b84e8b648214a227b085b29628c20` uses ogc-dsp on PowerPC. All 25 host tests and
both PowerPC library builds passed. OGWii/tmp log directories for host,
Wii and GameCube are weetoolz-check-motppj_r, weetoolz-check-v4i7817g
and weetoolz-check-sgvl8qkn. Host tests simulate mailbox acknowledgements.
Task attachment, scheduler events and actual DMA remain unverified.

## DSP program

SDK revision `3d6723d8412b9692e4e4113b22f13031d77d4620` embeds the 1184-byte mixer. Both PowerPC libraries
contain the exact bytes from the big-endian upstream header export.
The SDK README records the assembler and digest. All 26 host tests passed.
OGWii/tmp logs for host, Wii and GameCube are in weetoolz-check-q70rujxx,
weetoolz-check-5q789bf1 and weetoolz-check-i6nq9_sn. No DSP execution
or output comparison has been verified.

## PowerPC runtime

SDK revision `378406f30b2111c5194e1e7a22be920e8e5ca96e` adds cold attachment, DSP and AI callbacks,
cache operations and retirement polling. The 26 host tests exclude this
target module. Both PowerPC library builds and target Clippy checks passed.
OGWii/tmp logs for host, Wii and GameCube are in weetoolz-check-edq07p7y,
weetoolz-check-1qt6k17i and weetoolz-check-oypllha_. Independent review,
DOL execution, first sound and shutdown verification remain open.
