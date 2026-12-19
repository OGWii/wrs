# ANSND ADPCM address bounds

Reference: C libansnd `2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7`,
`src/ansndlib.c`. Both implementations map decoded sample `s` to
`16 * (s / 14) + s % 14 + 2` relative to the byte address converted
to nibbles. Rust's half-open loop `[start, end)` maps to C's inclusive
loop endpoints by passing `end - 1` as C's last sample. Valid
decoded start, loop address, coefficients, signed history and gain
have the corresponding register values.

The unlooped end is not identical. For 14 samples, C puts relative
nibble 18 in the end register; Rust puts nibble 15, the last data
nibble in the eight-byte frame. Preserve Rust's checked resident
span rather than treating C's next-frame address as a validated
sample. Raw header or padding positions and missing or inappropriate
loop history are outside the Rust method's supported inputs.
[The C arithmetic oracle](address-oracle.c) and its [output](address-oracle.txt)
show both conversions.

## Wii and GameCube parameter images

The [wire probe](wire.rs) and its [manifest](wire.Cargo.toml) at
base `b5f66946` passed 37 of 37 Dolphin fields under each clock
and console target. It reads production ANSND parameter blocks.
It checks valid Wii MEM2 and modeled GameCube ARAM spans, translated
start and loop endpoints, unlooped 14- and 15-sample endpoints,
history, coefficients, gain and flags, plus seven rejected inputs.
It does not play sound or claim real ARAM ownership.

| Target | DOL SHA-256 |
| --- | --- |
| Wii | `7b6a993eb22482948294505ec0d1d6a980bd9060ff6e0166538d2e8ecb9dfaa2` |
| GameCube | `cc65015844d02d9f4c019d3ec9a278a59b8ed60a31a6308103abf7b56baa2964` |

Copy the wire files to `probes/ansnd-adpcm-wire-ram/src/main.rs`
and `probes/ansnd-adpcm-wire-ram/Cargo.toml` in a disposable SDK
clone. Use normal PowerPC build flags and, for GameCube, the
[GameCube target build](../2026-12-19-aesnd-metrics/README.md#gamecube-dolphin).
Run [the wire verifier](verify-wire.py) with the matching ELF/DOL,
console flag, private NoGUI profile, and HBC debugger support.
No external media is needed.

## Wii Dolphin playback control

The [ADPCM probe](../../../../probes/ansnd-adpcm-addresses/src/main.rs)
exercised the production DSP path in Dolphin NoGUI 2609b-dirty
with LLE, a private profile and generated buffers only.
Six first post-mix banks matched all 1,440 signed PCM samples.
The two 14-sample Rust streams produced fourteen left-channel
samples of 2,048 then silence, regardless of opposite next-frame
guard content. Safely backed 15-sample controls placed the end
at nibble 18, the address calculated by C for 14, and produced
opposite guard values (16,383 and -12,288) at sample index 14.
The two loop fixtures began identically and selected the different
predictor histories at the first loop boundary.

This is a controlled end-address contrast using the Rust SDK,
not a C executable comparison or a GameCube playback result.
No production safety check was bypassed. No physical test ran.

Build in scratch with `cargo xtask build-dol ansnd-adpcm-addresses --bin ansnd-adpcm-addresses --manifest-path probes/ansnd-adpcm-addresses/Cargo.toml --no-dev --output "$WORK/ansnd-adpcm-addresses.dol"`.
Use the [playback verifier](../../../../probes/ansnd-adpcm-addresses/verify.py)
and the private HBC debugger support from
`79223e6dc9f9de996d68ba7981c7cd737e11db23`.
Wii DOL SHA-256:
`975cbb63cf6d9ce00795c200732b0bfba0aa028255ecd68a38cb3a374497f686`.
