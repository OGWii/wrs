# ANSND ADPCM guard probe

This diagnostic checks that ANSND rejects exact-block DSP ADPCM
without an initialized, mapped guard block, before attaching to
the DSP. It then plays a guarded test buffer and checks that the
guard does not add an audible sample.

## Build again

From the WRS checkout, select the revision that contains the
probe. Set `WORK` to an owned scratch directory according to the
workspace development standard. With the WRS PowerPC toolchain
installed, run:

```sh
cargo xtask build-dol ansnd-adpcm-guard --bin ansnd-adpcm-guard \
  --manifest-path probes/ansnd-adpcm-guard/Cargo.toml --no-dev \
  --output "$WORK/ansnd-adpcm-guard.dol"
```

Keep the generated manifest with the DOL. It identifies the
source revision, build mode, ELF and DOL digests. This normal DOL
is for private Dolphin verification. It is not authorization to
upload or run the probe on a Wii.

## What the probe checks

The preflight asks the production ADPCM layout builder to reject
three invalid cases: no guard, a seven-byte guard, and a mapped
range too short to include the complete guard. These cases only
build parameter images. They never start playback.

The valid buffer has 504 logical mono ADPCM samples and initialized
trailing storage. The probe checks all four retained output banks
against the integer decoder, including the 504 declared samples
and the silence after them. A pass also requires one real
FINISHED event and a successful DSP retirement. A persistent
screen result names the failed stage or reports PASS, without
requiring a debugger to interpret it on a Wii.

The related [pinned C comparison](../ansnd-pcm-parity/README.md#adpcm-natural-end-approved-boundary-difference)
shows the approved playback difference: the test C driver
emits a guard sample; WRS keeps the declared count. This probe
checks the WRS boundary and its guard backing. It does not claim
physical accelerator or callback timing results from Dolphin.

## Future physical Wii test

Do not run until the hardware owner has authorized this exact
test and the workspace's independent automatic recovery
procedure has been qualified, including a forced failure in
Dolphin and a working return to the loader. Follow the workspace
hardware rules when selecting the separately built development
artifact and its recovery configuration. A normal `--no-dev`
build, a guest timeout, and the on-screen report alone are not
substitutes for independent recovery.

When authorized, record the exact run's build revision and DOL
identity, start the probe using the approved launcher, capture
the visible PASS or FAIL page, and verify return to the loader.
Record the probe result and return separately. Do not infer a
console result from a downloaded or compiled DOL.
