# AESND timing and usage arithmetic

The pinned [libogc](https://github.com/devkitPro/libogc) revision is
`635e9e02878dbdc11a5077089e973df33a93fea5`. The C expressions in
`libaesnd/aesndlib.c` use `PPCTicksToUs`. The conversion uses the
reduced ratio before wrapping multiplication: 4/243 on Wii and 2/81
on GameCube. C narrows time to 32 bits at return. Usage instead
multiplies the full unsigned microsecond value by 100 before the
binary32 conversion and division by 2,000. It does not clamp at 100%.

Compile [the C oracle](oracle.c) twice against the pinned checkout
with `cc -std=c11 -O2 -I "$LIBOGC/gc" -D__wii__` and
`-D__gamecube__`, respectively. Compare the four output columns
(ticks, full microseconds, returned time, usage float bits) with
[Wii output](wii.tsv) and [GameCube output](gamecube.tsv).
The original WRS `7b5e5000` timing module disagreed on six of 16
vectors for each console in a direct host comparison. The corrected
module matched all 16 C vectors on each console. Three focused
module tests passed for each nominal clock.

## GameCube Dolphin

The probe deliberately exercises the production timing module without
initializing DSP playback. Copy the [manifest](gamecube.Cargo.toml)
and [probe source](gamecube.rs) to `probes/aesnd-metrics-gc/Cargo.toml`
and `probes/aesnd-metrics-gc/src/main.rs` in a disposable SDK clone.
Build with the pinned nightly and the repository's GameCube target,
linker script, and flags:

```sh
RUSTFLAGS="-C linker=rust-lld -C panic=abort -C link-arg=-T$SDK/targets/powerpc-nintendo-none.ld --check-cfg=cfg(gamecube) --cfg=gamecube" \
  rustup run nightly cargo build --release --offline \
    --manifest-path "$SDK/probes/aesnd-metrics-gc/Cargo.toml" \
    --target "$SDK/targets/powerpc-nintendo-gamecube.json" \
    --target-dir "$WORK/gamecube-target" \
    -Z json-target-spec -Z build-std=core,alloc \
    -Z build-std-features=compiler-builtins-mem
```

Convert the matching ELF with `cargo xtask elf-to-dol`. Run the
[verifier](verify-gamecube.py) with the ELF, DOL, NoGUI Dolphin,
the HBC `tools` directory for debugger support, the built xtask
executable, a new short scratch run path, and the GameCube oracle
output. Its `--help` lists the flag names. Use HBC support at
`79223e6dc9f9de996d68ba7981c7cd737e11db23`.

Dolphin NoGUI 2609b ran in GameCube mode in separate private profiles.
The baseline missed ten of 32 measurement fields; the candidate
matched all 32 and the completion marker. Conversion of each tracked
ELF reproduced the corresponding DOL. Candidate DOL SHA-256:
`621cdbe0c79046c2c269fc3918ef14df13b981720ca19e63c9ab602fc345e7eb`.
Baseline DOL SHA-256:
`49ae79b45d73c9fda6530826949a901fada09c6f43a97a85d7a6d9750e802d86`.

No audio output, peripherals, or physical hardware were verified by
this GameCube probe. Reset/re-init metric retention is outside the
arithmetic change and remains a separate parity item.

## Wii Dolphin

The [native probe](../../../../probes/ogc-system-probe/src/aesnd_native_probe.rs)
ran 121 checks with zero failures and 13 valid reports in NoGUI 2609b-dirty
with headless Metal, a private firmware-only NAND and virtual SD off.
The deterministic part matched exact C values and float bits. Real
DSP cycles verified completed and paused timing and exact usage through
both the raw and typed APIs. Only timing arithmetic changed; callback
order and lifecycle code were not modified.

Build the probe with
`cargo xtask build-dol ogc-system-probe --bin aesnd_native_probe --probe-features dolphin-automation --no-dev --output "$WORK/aesnd_native_probe.dol"`.
Use the project's private Dolphin runner for the probe. Wii DOL SHA-256:
`f96cba12705dd36cd0a3ba076c7a6c69853f6cf6f993e29d7b18ed062af8964b`.
