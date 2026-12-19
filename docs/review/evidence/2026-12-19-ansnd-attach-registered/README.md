# ANSND registered attachment

Pinned C libansnd `2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7`
uses the caller's numeric sample rate in
`ansnd_initialize_samplerate` (`src/ansndlib.c:783–841`).
It sets the callback and opaque context separately (`:1584–1593`),
looks them up for each completed mix (`:734–737`), and starts
DMA as part of initialization.

Rust `attach_registered` copies the registered callback under
the interrupt guard and forwards the caller-selected typed rate.
The same exclusive normal thread owns attachment and callback
registration. DMA stays off until explicitly started. Unlike C,
Rust uses exclusive ownership, typed failures and a Rust callback
with a typed PCM block instead of a pointer, size and context.
A separate registration call can update a non-retiring live
attachment; this probe only changes registration while detached.

## Wii Dolphin

In private Wii Dolphin NoGUI 2609b-dirty (LLE interpreter), the
[Wii probe](../../../../probes/ansnd-active-count/src/main.rs) passed
35 fields, including 10 specific to direct `attach_registered`.
It switched from the previous 48 kHz run to requested 32 kHz,
left DMA off until explicitly started, and invoked only the
registered postmix callback. After retirement, a distinct
callback replaced the first registration and ran on the second
attachment while the old one stayed quiet. Both retirements left
DMA off and reported `NotReady`; clearing returned the expected
second callback. Use the [Wii build and verifier](../2026-12-19-ansnd-active-count/README.md#wii-dolphin).
Fixture DOL SHA-256:
`824d89bc472dd36c4a39275d9726174e61a3a76ab115a4850ad21ee82a7f375b`.

## GameCube Dolphin

The separate GameCube LLE interpreter probe passed all 28
fields. Direct explicit 32 kHz attachment used callback A only
after DMA started; after retirement, direct explicit 48 kHz
attachment used registered B while A stayed quiet. With
registration cleared, a third attachment at requested 32 kHz
continued producing voice callbacks and reported zero active
voices without invoking either previous postmix callback.
Final retirement disabled DMA and returned to `NotReady`.
The matching ELF reconverted to the same fixture DOL, SHA-256:
`c162706d8963f9a26d369be8b0183a80dfb21e5f053aa0a94d7f88952111b795`.

Copy the [manifest](gamecube.Cargo.toml) to
`probes/ansnd-attach-registered-gc/Cargo.toml` and the
[probe source](gamecube.rs) to its `src/main.rs` in a disposable
checkout. Use the [GameCube build flags](../2026-12-19-aesnd-metrics/README.md#gamecube-dolphin)
and the [private verifier](verify-gamecube.py) with the matching
ELF and DOL. Use HBC debugger support at
`79223e6dc9f9de996d68ba7981c7cd737e11db23`. If the native
macOS nightly linker cannot find `libLLVM.dylib`, set
`DYLD_LIBRARY_PATH` to the nightly toolchain's `lib` directory.

The probes run the unchanged production Rust attachment path.
They do not test a native C executable, physical hardware or
replacement while attached.
