# AESND metric retention through reset and re-init

The pinned C reference is libogc
`635e9e02878dbdc11a5077089e973df33a93fea5`,
`libaesnd/aesndlib.c`. Reset and initialization do not write the
last elapsed interval. The DMA callback calls the user callback,
then clears the metric only if the process is unpaused and the DSP
task is ready. That clear precedes voice selection, including an
empty voice list.

WRS now preserves the raw elapsed ticks across state replacement,
under its existing interrupt lock. The prior task's readiness,
active start timestamp, and output request are still discarded. No
callback ordering or public signature changed. The independent
review confirmed this boundary; isolated Rust cycle tests passed
4/4 with each console clock.

## GameCube Dolphin

A standalone normal-mode probe called the production AESND, DSP,
AI and ARAM paths. It waited for a nonzero measurement, paused and
reset, sampled after masked re-init, observed paused DMA callbacks,
then unpaused with no voices and observed a cleared metric. Baseline
`df403c45`: 11/14 checks passed; the three failures were the lost
timing/usage fields around re-init and the paused callbacks.
Candidate: 14/14 passed. Dolphin NoGUI 2609b-dirty ran in GameCube
mode with private profiles, Null graphics, HLE audio, and no USB Gecko.

| Build | DOL SHA-256 |
| --- | --- |
| Baseline | `5934fad9fef4f284b7c746224953feba6895c2cd4475d8fe5f5273f1277b92e3` |
| Candidate | `cce25ecbaebfb85ba8329f2b9143ba3104f9e63f2d61efd9ae9cca2d71472de9` |

Copy the [manifest](gamecube.Cargo.toml) and [source](gamecube.rs)
to `probes/aesnd-retention-gc/Cargo.toml` and
`probes/aesnd-retention-gc/src/main.rs` in a disposable SDK clone.
Use the [GameCube timing build flags](../2026-12-19-aesnd-metrics/README.md#gamecube-dolphin)
with the new package name. Convert the matching ELF to DOL with xtask
and run the [verifier](verify-gamecube.py) with the ELF, DOL, NoGUI
binary, xtask executable, and a private short work path. The HBC
debugger support import comes from HBC's `tools/` directory at
`79223e6dc9f9de996d68ba7981c7cd737e11db23`; see `--help`.

## Wii Dolphin

The [native probe](../../../../probes/ogc-system-probe/src/aesnd_native_probe.rs)
tested the same production entry points and exact raw usage bits.
With the same probe on both implementations, baseline reported
124 passes and two failures: it cleared metrics on re-init and
reported zeros in later paused callbacks. The candidate passed all
126 checks, including both reset measurements and the eligible
unpaused clear with no voices. Normal `--no-dev` DOLs ran in NoGUI
2609b-dirty with headless Metal, private firmware-only NAND profiles,
and virtual SD disabled.

| Build | DOL SHA-256 |
| --- | --- |
| Baseline | `f448e8edf5b30cf8d61adc274a4f58510972cfb8709715220ebb7b4e506e5887` |
| Candidate | `d83efb528d2316625cf09bd51ade3fe47288496807abeb2bfe2310fbb986a3a6` |

Build with `cargo xtask build-dol ogc-system-probe --bin aesnd_native_probe --probe-features dolphin-automation --no-dev --output "$WORK/aesnd_native_probe.dol"`.
These results do not establish behavior on physical Wii or GameCube.
