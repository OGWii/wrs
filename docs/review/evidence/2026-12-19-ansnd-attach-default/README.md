# ANSND default attachment

Pinned C libansnd `2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7`,
`src/ansndlib.c:779–781`, selects 48 kHz on both consoles.
Its initialization waits for the DSP and starts DMA inside the call
(`:839–841`). C keeps its registered audio callback and context
separate from that lifecycle (`:230–231`, `:1584–1593`).

Rust `attach_default` chooses the console's 48 kHz output and takes
the registered postmix callback. It leaves DMA off until the caller
explicitly starts it. The callback takes a typed PCM block rather
than a C pointer, length and context. The distinct Rust startup,
retirement and typed errors are not C ABI or lifecycle parity.

## Wii Dolphin

The [Wii probe](../../../../probes/ansnd-active-count/src/main.rs)
passed 25 fields in private Wii Dolphin NoGUI 2609b-dirty with the
LLE interpreter. The default phase starts after a real 32 kHz
attachment retires. It verifies 48 kHz cold, no pre-start postmix,
and that explicit DMA start uses the registered postmix callback
rather than the earlier explicit one. Retirement stops DMA,
reports `NotReady`, and leaves registration until explicitly cleared.

Use the [normal Wii build and verifier](../2026-12-19-ansnd-active-count/README.md#wii-dolphin).
The initial fixture DOL SHA-256 was
`4925965f5a577ddf4f1995c3cad7080f8fc063bb5948f31e4c76fbafae3c256d`.

## GameCube Dolphin

The standalone probe passed all 23 fields in a private GameCube
LLE interpreter profile with Gecko off. A real 32 kHz control
ran before default attachment. The default changed AI to 48 kHz,
left DMA off with no callback and returned `NotReady` before
publication. Explicit startup ran the registered callback, reported
zero active voices, and did not call the old explicit callback.
Retirement stopped DMA and retained the registration until it
was cleared. Matching ELF conversion reproduced the DOL;
DOL SHA-256:
`1044e726558f42054a581ca5fb560f9e5daa332caadb6f1bd04c44a5a0f840c7`.

Copy the [manifest](gamecube.Cargo.toml) to
`probes/ansnd-attach-default-gc/Cargo.toml` and the
[probe source](gamecube.rs) to its `src/main.rs` in a disposable
checkout. Use the [GameCube build flags](../2026-12-19-aesnd-metrics/README.md#gamecube-dolphin)
and [private verifier](verify-gamecube.py) with the matching ELF and DOL.
The verifier takes the HBC tool directory at
`79223e6dc9f9de996d68ba7981c7cd737e11db23`.

This verifies default attachment in Dolphin, not the independent
`attach_registered` entry point, C executable behavior, or physical
AI/DSP. No runtime implementation changed.
