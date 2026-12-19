# ANSND voice allocation

Pinned C libansnd: `2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7`,
`src/ansndlib.c:868–927`. For an initialized C pool, allocation
selects the lowest unused slot from 0 through 47, clears it, and
reports exhaustion when all slots are used. Erase requests keep the
slot occupied until completion. WRS matches those slot-selection and
ownership rules. It uses a detached per-owner `Voices` pool and typed
errors rather than the C global initialization gate and numeric error
ABI. The probes explicitly complete safe erasure with no DSP consumer;
they do not verify asynchronous erase callbacks or make stale IDs safe.

## Wii Dolphin

The [production-method probe](../../../../probes/ansnd-allocate/src/main.rs)
passed all 58 checked fields in private Wii NoGUI. It checked all
48 IDs in ascending order, typed exhaustion, a still-retiring lower
slot, higher-slot reuse after completion, and lowest completed
slot reuse. No DSP playback or physical hardware was involved.

DOL SHA-256:
`1acdc0fcbb859e02616fa1823a574416429222768ae6276395a4e09af3eb176a`.
Build the normal probe with `cargo xtask build-dol ansnd-allocate --bin ansnd-allocate --manifest-path probes/ansnd-allocate/Cargo.toml --no-dev --output "$WORK/ansnd-allocate.dol"`.
Use the [Wii verifier](../../../../probes/ansnd-allocate/verify.py)
with its flags from `--help`, the matching ELF/DOL, a private
profile, and the HBC `tools` directory at
`79223e6dc9f9de996d68ba7981c7cd737e11db23`.

## GameCube Dolphin

The private GameCube NoGUI probe passed 112 checked fields.
It filled the pool twice in ascending order, repeatedly checked
`Full`, completed a higher-slot erase before a lower one, confirmed
no stale configuration on reuse, and drained the pool in reverse
order. DOL SHA-256:
`3137a0f283c6e7bf4c4ab405be07ffdc5af288c8c759c45c8624a9cd7d2347ca`.
Copy the [manifest](gamecube.Cargo.toml) and [source](gamecube.rs)
into `probes/ansnd-allocation-gc/` in disposable SDK scratch and
use the [GameCube target build flags](../2026-12-19-aesnd-metrics/README.md#gamecube-dolphin)
with that package. Use [the verifier](verify-gamecube.py) with the
matching ELF/DOL, HBC support and a private profile.
