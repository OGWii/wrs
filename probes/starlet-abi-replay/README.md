# Starlet ABI CPU replay

This opt-in probe runs a linked big-endian ARM926 executable on the host.
It exercises the real SDK GameCube USB report decoder behind a small,
synthetic C-to-Rust boundary. It does not build or patch either loader.

From the repository root, with the SDK nightly (including `rust-src`),
an ARM EABI GCC/binutils toolchain, and Python 3:

```sh
python3 -m venv /tmp/starlet-replay-venv
/tmp/starlet-replay-venv/bin/python -m pip install -r probes/starlet-abi-replay/requirements.txt
PYTHON=/tmp/starlet-replay-venv/bin/python probes/starlet-abi-replay/run.sh
```

Set `ARM_CC` if your `arm-none-eabi-gcc` is not on PATH. The runner uses a
locked probe-only Cargo workspace and deletes temporary outputs on exit.
Neither the probe's Python packages nor its C toolchain are SDK dependencies.

## What runs

The probe hands a synthetic completion (returned length and an input
offset) to real compiled C. C calls the production Rust decoder through
AAPCS, then publishes a two-word fixture mailbox. Tests check mixed ports,
exact big-endian output bytes, padding preservation, unaligned inputs and
the last bounded offset, rounded 32-byte cache ranges, and that invalidation
precedes the read and flush precedes requeue. Rejected completions, invalid
offsets and malformed input cannot overwrite the previous mailbox.

The reusable `arm_replay.ArmReplay` helper takes a linked, symbolized
big-endian ARM EABI5 ELF. It maps its loadable regions and a guarded stack,
then runs a named ARM-state function with up to four integer argument
registers and a fixed execution budget. Hook only explicitly named platform
functions. In the fixture the hooks stand in for cache and requeue calls;
the C/Rust code between them runs as compiled. Keep test-specific memory
addresses, event assertions and report fixtures outside the helper.

The approach builds on the [Nintendont Starlet pilot at 16dbebd5](https://github.com/WeeToolz/Nintendont/tree/16dbebd5a6d6c92c69d7f6725604913155244b97).
No Nintendont source is incorporated in this probe. The fixture mailbox is
not a Nintendont or USB Loader GX wire format.

## Limits

These checks are CPU-replay evidence only, not Dolphin, IOS, or physical
Wii evidence. They verify call order and byte layout, not actual cache
coherency, bus timing, input latency, interrupt races, Bluetooth pairing,
or the PowerPC side of an in-game handoff. An ELF must be a static
ARM-state build with symbols; this runner is not a whole-console emulator.
