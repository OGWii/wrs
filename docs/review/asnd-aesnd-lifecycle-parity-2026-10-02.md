# ASND/AESND lifecycle parity pass

Date: 2026-10-02

This pass rechecked the current Rust audio implementations against `libasnd/asndlib.c` and `libaesnd/aesndlib.c` after the larger AESND playback work. It intentionally targets observable lifecycle/status differences rather than replacing the Rust CPU mixers with libogc DSP tasks.

## ASND

`ASND_End` in C only stops DMA, unregisters its DMA callback, removes the DSP task, and clears `asnd_inited`. It does not clear `global_pause`, `global_counter`, `global_callback`, DSP timing, or `sound_data`. Rust now follows that state-retention rule; `reset_runtime_state` remains centralized in the first-time `init` path.

C `ASND_StatusVoice` first derives unused/working status and then overwrites it with waiting when `VOICE_PAUSE` is set. Rust now uses the same precedence, so a paused inactive voice reports `SND_WAITING`.

## AESND

C calls `AUDIO_RegisterDMACallback(__audio_dma_callback)` on every `AESND_Init`, even when AESND is already initialized. Repeated init does not clear global pause or voice state. Rust now does the same.

C `AESND_Reset` unregisters the DMA callback with `NULL`; it does not restore whatever callback happened to be present before AESND initialization. The Rust-only previous-callback bookkeeping was removed. Reset now leaves PB/command state intact until the next first-time init, while advancing the internal software-mixer session so an in-flight callback cannot commit stale work after reset.

## Remaining architectural difference

Both Rust audio implementations still use CPU-side mixing where C uses DSP tasks. Current source covers the previously identified sample-format, frequency-phase, playback, and metric gaps, but exact DSP scheduling, callback deadlines, and bit-exact output require target hardware validation.

## ASND pause flag safety difference

Pinned C `ASND_PauseVoice` in `libasnd/asndlib.c` uses a separate read and
write to change the pause bit. The former Rust setter used the same pattern.
If the native DMA callback completes a voice between those two operations,
the old write can restore active bits for a slot that no longer owns audio.

The Rust setter now changes only the pause bit in one atomic operation.
It keeps the C return values and valid index range. A paused empty voice
still reports waiting and remains available.

An instrumented host check placed completion after the old read and
reproduced stale active bits for set and clear. An inert production-shared
target probe passed 11 named checks on Wii and 11 on GameCube in Dolphin.
The tests did not start audio or DSP, run the native callback, or inject a
live interrupt. Physical behavior and timing remain unverified. This is
a safety improvement, not a new claim of C parity.

## ASND first-service pause state

Pinned C clears the pause bit with the other update bits when it services
a newly set voice. The ordinary volume-only update does not clear pause.
The Rust raw API uses the same masks. The Rust-only owned voice keeps
an explicit pause when it first receives service. The mixer checks
activity and matches the mask to the current owner with interrupts
disabled, then restores the interrupt state before any callback.
This does not change the pause setter or volume-only updates.

The C first and later admission masks matched the Rust helper in the
inert host comparison. A private Dolphin fixture passed ten named cases
on Wii and ten on GameCube. It checked the production-shared masks and
cold public status. It did not run audio playback, the native mixer
callback, or physical hardware. Timing and callback order remain open.

## ASND buffer ownership query

Pinned C masks external interrupts while testing pointer membership. The
Rust query now uses the existing interrupt guard for all three reads. This
prevents an IRQ from promoting a pending buffer between those reads. It
does not make the full foreground mixer or its callback path atomic.

No-audio Wii and GameCube Dolphin runs checked busy and free answers,
invalid slots, return to the incoming interrupt state, and the result
after pending-buffer promotion. The supplemental C fixture stages that
record without running the DSP path. The exact linked Rust instructions
confirm that every membership read is inside the guarded region. No
live interrupt injection, playback, or physical console was tested.

## Shared AESND interrupt guard

The private AESND state lock reuses the SDK interrupt guard. This keeps
the same lock and restore points and adds the shared synchronization
instruction after each MSR update. Native reset still reads the current
interrupt-enable bit at the existing preflight point.

No-audio Wii and GameCube Dolphin runs verified allocation and full-table
return, free and reuse, delay and callback registration, and restoration
of an already masked caller. Linked checks confirmed acquire and restore
on every returning path in the examined lock users. No callbacks were
invoked; audio, DSP, DMA and physical timing were not tested. This
consolidation is not evidence of a reproduced runtime timing fault.
