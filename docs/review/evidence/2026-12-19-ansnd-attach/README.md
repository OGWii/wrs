# ANSND audio attachment

Pinned C libansnd `2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7`,
`src/ansndlib.c:782–843`, initializes AI and the DSP task,
waits for DSP readiness and starts DMA in one call. A repeat
can reconfigure AI. Rust reserves exclusive ownership and separates
task attachment from explicit DMA start. It rejects an otherwise
valid duplicate with `Busy` without changing the working sample
rate or callbacks. Invalid input can fail before that ownership
check. The interfaces are not exact lifecycle or C ABI equivalents.

Rust preflights the rate and layout, publishes its descriptor
after preparing the pinned buffers, and releases the private slot
if the scheduler rejects it. The tests below did not force
scheduler rejection or layout failure. They do not establish a
full AI rollback on failure.

## Wii Dolphin

The [Wii probe](../../../../probes/ansnd-active-count/src/main.rs)
passed 19 checks in private Wii Dolphin NoGUI 2609b-dirty with the
LLE interpreter, including the ten earlier count assertions.
A cross-console rate was rejected without changing state; cold
attach left DMA off; valid duplicate attaches before and after
DMA start did not change either callback or the 48 kHz rate.
After clean retirement a cold 32 kHz reattach used the replacement
callbacks and retired cleanly again. DOL SHA-256:
`dcef7b4eb464504829a5a94b7c6b8ec3c79a661e7c331dbfda0733902339edc0`.
Use the [normal Wii build and verifier](../2026-12-19-ansnd-active-count/README.md#wii-dolphin)
for the updated probe. This exercises `attach`, not the separately
scoped `attach_default` or `attach_registered`.

## GameCube Dolphin

A separate private GameCube LLE probe passed all 27 fields.
Cold attach left DMA off, a valid duplicate returned `Busy`
and retained the initial callbacks, explicit startup produced
publications, and both the original 48 kHz task and the later
32 kHz task retired with DMA off. A wrong-console rate was
rejected. DOL SHA-256:
`407d3491c63970904a431cf9e670515f7d45cda60ad6f43e9280f5cb972ce269`.
Copy the [manifest](gamecube.Cargo.toml) and [source](gamecube.rs)
to `probes/ansnd-attach-gc/` in a disposable SDK checkout, use the
[GameCube build flags](../2026-12-19-aesnd-metrics/README.md#gamecube-dolphin),
and run the [private verifier](verify-gamecube.py) with the
matching ELF and DOL. No external media or physical hardware was used.
