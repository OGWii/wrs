# ANSND PCM parity

Run [the native C control](oracle.c) and [the Rust probe](src/main.rs)
separately in private headless Dolphin profiles. Each plays the same
1,536-frame signed mono PCM16 input, at 48 kHz and unity pitch, with
left gain 0.5 and right gain 0.25. Both start at frame zero without
a loop or delay. The targets use flushed main memory on Wii and
confirmed ARAM DMA on GameCube.

Each guest counts leading silent callbacks, then retains exactly
three consecutive 960-byte completed banks, including any later
silence. A guest reports success only after it captures all three.
The verifier checks alternate bank pointers, matches each DOL
with its ELF, and requires LLE DSP activity in the emulator capture.
The [comparison](compare.py) checks every byte and independently
checks signed right/left values at six fixed interior frames.

## Result

Dolphin NoGUI 2609b-dirty ran all four normal builds with the LLE
interpreter and no host audio output. Each console matched all
2,880 retained bytes between C and Rust. The complete PCM SHA-256
was `e8d45958ca7e24c92f38ca94a9f47c4f3b412e1b2ee47b9e46da9300af939edf`
on both consoles. C exposed three leading silent callbacks before
the first retained bank. Rust exposed none. The verifier records
the difference separately; it does not remove silence after the
first retained bank or qualify callback startup timing.

This is one waveform, rate, gain pair and voice. It does not show
parity for non-unity resampling, gain limits, clipping, voice
ordering, looping, ADPCM, or physical output. No production Rust
implementation changed and no physical console ran.

## Reproduce the native C fixtures

Use [libansnd 2143d0bc](https://github.com/ExtremsCorner/libansnd/tree/2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7)
and [libogc2 17ad8523](https://github.com/extremscorner/libogc2/tree/17ad8523181bc71258c4eb4ac4aacdd5169298ac).
Keep the first checkout read-only. Build libogc2's base archive
for both targets in a disposable checkout with
`make wii cube 'LIBRARIES=$(OGCLIB).a'` and the devkitPPC tools
on PATH. Set `DEVKITPRO` and `DEVKITPPC` to the installed toolchain
paths. No system installation is required.

The C checkout does not contain a generated mixer header. The
local gcdsptool rejects the pinned syntax (`subp'lsn`). Assemble
the unchanged C checkout's `src/dspmixer.s` with WRS's
[assembler](../../crates/media/ansnd/dsp/assembler.rs). The helper
derives the C header only after the 1,184-byte result matches the
independently recorded upstream export digest. This is an
independent C CPU driver with identical DSP instructions, not a
second independent assembler implementation.

Run [build-reference.sh](build-reference.sh) with the WRS,
libansnd, libogc2 and scratch paths to build the two native fixtures.
It uses GCC and elf2dol from the installed devkitPro toolchain.

## Reproduce the Rust fixtures

Build the Wii probe as a normal DOL:

```sh
cargo xtask build-dol ansnd-pcm-parity --bin ansnd-pcm-parity \
  --manifest-path probes/ansnd-pcm-parity/Cargo.toml --no-dev \
  --output "$WORK/rust-wii.dol"
```

For GameCube, use the same manifest and source with the
[GameCube build flags](../../docs/review/evidence/2026-12-19-aesnd-metrics/README.md#gamecube-dolphin).
Convert the matching ELF with `cargo xtask elf-to-dol`.

Use [verify.py](verify.py) with the matching ELF and DOL, a new
run path, and the debugger support at HBC
`79223e6dc9f9de996d68ba7981c7cd737e11db23`. Select `--backend c`
with elf2dol, or `--backend rust` with the built xtask executable.
Use `compare.py C_RUN RUST_RUN` once for each console.
