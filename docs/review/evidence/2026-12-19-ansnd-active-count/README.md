# ANSND active voice count scope

Pinned C libansnd:
`2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7`.
The C DSP request handler (`src/ansndlib.c:690–738`) synchronizes
updated or completed voices before counting RUNNING. Paused or
delayed voices still count when RUNNING remains set. The C getter
(`src/ansndlib.c:1566–1581`) returns a stored count when the
library is initialized, including before a new request publishes
a count. It accepts a null output pointer after initialization.

WRS `ansnd::dsp::runtime::active_voice_count` reports the last
acknowledged publication, not an audible voice count. It decodes
RUNNING from the last submitted big-endian parameter blocks. It
requires the exclusive owner outside callbacks, returns
`NotReady` before a fresh publication or during retirement, and
returns `MailTimeout` while an outstanding command still owns
the data. Rate quiescence also invalidates the published count.
These ownership and freshness rules are not the C ABI or lifecycle
contract. Exact C getter parity remains open. Compare only
synchronized RUNNING voices at the corresponding publication
boundary; do not infer equivalence for arbitrary callback edits.

## GameCube Dolphin

A private GameCube NoGUI 2609b-dirty run with the DSP LLE interpreter
passed 14 checks. The actual ANSND DSP, AI and ARAM paths ran.
The probe sees `NotReady` before attachment and before the first
acknowledged publication, then reads counts of 0, 3, 2, and 0.
The three-voice publication contains one ordinary running voice,
one paused running voice, and one delayed running voice.
A PAUSED block without RUNNING does not contribute. No pending
mail failure was injected. No audio-output quality or physical
result is claimed. The same ELF/DOL did not publish counts under
HLE; that run is not a count mismatch or a pass.

DOL SHA-256:
`065d0325807db2615ddf4f5650276c90d06a57eab84820f4371c0201ebe1825f`.
ELF SHA-256:
`02196a827600b6afab45a06a54d4780babc779ed833110b834ccae66c1f9d590`.

To reproduce, copy the [manifest](gamecube.Cargo.toml) and
[probe source](gamecube.rs) to `probes/ansnd-active-gc/Cargo.toml`
and `probes/ansnd-active-gc/src/main.rs` in disposable SDK scratch.
Use the [GameCube build flags](../2026-12-19-aesnd-metrics/README.md#gamecube-dolphin)
with package `ansnd-active-gc`. Convert the matching ELF with xtask
and use the [private LLE verifier](verify-gamecube.py). Its help lists
the flags; the HBC debugger support directory is `tools/` at
`79223e6dc9f9de996d68ba7981c7cd737e11db23`. The fixture contains
freshly generated aligned zero PCM and does not use external media.

## Wii Dolphin

The [Wii probe](../../../../probes/ansnd-active-count/src/main.rs)
passed all ten checks in private Dolphin NoGUI 2609b-dirty with
the LLE interpreter. It observed 0 idle, 1 ordinary running,
2 with a paused running voice, 3 with a delayed running voice,
and 0 once all stopped. It also observed nonzero mixed PCM,
retired the runtime, and received `NotReady` outside an attachment.
No audio was measured on a physical device.

Build the normal DOL from the SDK root:
`cargo xtask build-dol ansnd-active-count --bin ansnd-active-count --manifest-path probes/ansnd-active-count/Cargo.toml --no-dev --output "$WORK/ansnd-active-count.dol"`.
Run the [Wii verifier](../../../../probes/ansnd-active-count/verify.py)
with its `--help` flags, a disposable scratch profile and the same
pinned HBC debugger support specified above. DOL SHA-256:
`fadfcef129d503ae3e2fa6e8098abbcb43c7feb3b1623d2b0e11116c1572873d`.
