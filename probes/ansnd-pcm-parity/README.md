# ANSND PCM parity

Run [the native C control](oracle.c) and [the Rust probe](src/main.rs)
separately in private headless Dolphin profiles. Each plays the same
1,536-frame signed mono PCM16 input at unity pitch, with left gain
0.5 and right gain 0.25. Output is nominally 48 kHz. Input defaults
to 48 kHz; select 24 kHz to exercise resampling. Both start at frame zero without
a loop or delay. The targets use flushed main memory on Wii and
confirmed ARAM DMA on GameCube.

Each guest counts leading silent callbacks, then retains exactly
three consecutive 960-byte completed banks, including any later
silence. A guest reports success only after it captures all three.
The verifier checks alternate bank pointers, matches each DOL
with its ELF, and requires LLE DSP activity in the emulator capture.
The [comparison](compare.py) checks every byte and independently
checks signed right/left values at fixed interior frames. Both guests
report the actual compiled input rate. The verifier rejects a run
if that rate does not match the requested rate.

## Result

For the unity fixture, Dolphin NoGUI 2609b-dirty ran all four normal builds with the LLE
interpreter and no host audio output. Each console matched all
2,880 retained bytes between C and Rust. The complete PCM SHA-256
was `e8d45958ca7e24c92f38ca94a9f47c4f3b412e1b2ee47b9e46da9300af939edf`
on both consoles. C exposed three leading silent callbacks before
the first retained bank. Rust exposed none. The verifier records
the difference separately; it does not remove silence after the
first retained bank or qualify callback startup timing.

## 24 kHz input

The half-rate runs matched all 2,880 retained bytes separately on
Wii and GameCube. The pinned C frequency calculation
(`src/ansndlib.c:348–374`) produces relative Q16.16 `0x00008000`
on Wii and `0x00007FE3` on GameCube. The GameCube clock for this
mode is 54 MHz divided by 1,124. Both relative rates select the
DSP's sinc resampler rather than the unity bypass
(`src/dspmixer.s:394–456,509–527`). The captures on the two
consoles are not interchangeable.

| Console | Complete PCM SHA-256 |
| --- | --- |
| Wii | `9f245d5686730a7ad236bbdf453cbc16465b7f01e9395486acde8166dd7221c7` |
| GameCube | `f56c5e645d8ee66e0a98f3e65b4367959f41d6acdc3f3d6026994e2cfc0203f0` |

The check compares every retained byte with the C fixture on the
same console. It separately checks the ideal signed right/left
gains at output frames 120, 360 and 600. Each 120-input-frame
plateau spans about 240 output frames at this input rate, so
these positions distinguish the half-rate fixture from unity.
The gain check allows at most 16 signed PCM units of error.
All six values on each console matched the ideal values exactly.

This resampling fixture uses one waveform, gain pair and voice.
Other resampling ratios remain open.

## Two-voice clipping

The clip fixture starts two full-gain voices in one DSP cycle.
Both use the same signed mono 48 kHz input. Successive 120-frame
plateaus are +30000, −30000, +4096, −4096, +24000 and −24000.
The pinned C driver sets full gain to Q15 `0x7FFF`
(`src/ansndlib.c:445–446`). The DSP mixes and stores signed
high words (`src/dspmixer.s:357–366`). Independently of the
complete C/Rust byte comparison, each channel must give
+32767, −32768, +8190, −8192, +32767 and −32768 at the six
plateau centers. The middle pair is the non-clipping control.

Wii and GameCube matched 2,880 bytes per console against native C,
including transitions, and matched all six stereo oracle frames.
The clip PCM SHA-256 on both consoles was
`33990503af638b8cdfbfe64e922d9bb22e5ef13dfbee7c62212fcb25a7371869`.
The repeated rails can make the first and third banks identical.
The verifier still requires three captured banks, alternating
bank addresses and different data in at least two banks.

No production Rust code changed and no physical console ran.
This test does not establish mixer parity with unequal voice
gains, voice-order effects, looping, ADPCM or physical output.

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
Pass the optional rate `24000` for the half-rate fixture, or
`48000 clip` for clipping. Use a different scratch parent for
each rate and profile.

## Reproduce the Rust fixtures

Build the Wii probe as a normal DOL:

```sh
cargo xtask build-dol ansnd-pcm-parity --bin ansnd-pcm-parity \
  --manifest-path probes/ansnd-pcm-parity/Cargo.toml --no-dev \
  --output "$WORK/rust-wii.dol"
```

Use `--probe-features half-rate` for 24 kHz input or
`--probe-features clip` for the two-voice Wii build.

For GameCube, use the same manifest and source with the
[GameCube build flags](../../docs/review/evidence/2026-12-19-aesnd-metrics/README.md#gamecube-dolphin).
Use `--features half-rate` or `--features clip` in the GameCube Cargo build.
Convert the matching ELF with `cargo xtask elf-to-dol`.

Use [verify.py](verify.py) with the matching ELF and DOL, a new
run path, and the debugger support at HBC
`79223e6dc9f9de996d68ba7981c7cd737e11db23`. Select `--backend c`
with elf2dol, or `--backend rust` with the built xtask executable.
Pass `--source-rate 24000` for the half-rate run or
`--profile clip` for the two-voice run. Use
`compare.py C_RUN RUST_RUN` separately for each console and rate,
with `--profile clip` for clipping.
The unity runs must also match the retained unity SHA-256.
