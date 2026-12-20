# ANSND voice control

This is an altered Rust port of [libansnd](https://github.com/ExtremsCorner/libansnd/tree/2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7).
Original contributors in the pinned history include James Sawyer, Extrems and Oaisus.
Copyright (c) 2025-2026 James Sawyer. See [LICENSE.md](LICENSE.md) for the original zlib notice.

One service owns the 48 slots. Calls change pending state only. Borrowed sample
slices must outlive the pool that holds them. A stop request does not release
the samples. The service must wait for consumer release and the ERASED callback
before it completes an erase. Discard a slot ID after deallocation.

## Safety differences from the C reference

- Check both configurations before a linked control change. Check the effective
  rate on both voices before a pitch change. Reject nonfinite gains and rates.
- Check the full slice length with checked arithmetic. Require complete ADPCM
  frames. Reject invalid start positions and empty or reversed loop intervals.
- Reject changes to retiring slots and configuration changes during playback.

## Integration limits

The PowerPC runtime requires independent review. Before DMA, validate the complete physical
Wii MRAM or GameCube ARAM range and keep ownership until completion. The service
must serialize callback reentry and keep both output banks until shutdown completes.
Test the 128-byte parameter block layout and byte order, DSP mailbox transitions,
240-frame output, streaming refill, loop units and timing on each target.
See the libansnd-rs parity ledger for open contracts.

The PCM address builder checks the entire byte span against Wii memory banks
or supplied GameCube ARAM bounds. It rejects odd 16-bit addresses and starts
at or beyond the loop end. Fresh PCM and ADPCM images include signed gains,
voice flags, relative frequency, filter step and initial sample ring positions.
After DSP release, update_mix applies gains and pitch to the same voice image.
It preserves the newest samples when the ring size changes. The pinned C loop
compares a slot index with the wrapping register. For a four-sample ring the
register holds 3 and valid slots are 12 through 15. Rust wraps within those
slots. Verify this difference against DSP playback before accepting parity.
The caller still must prove allocation ownership and keep the mapping live.

The ADPCM builder accepts decoded sample offsets and standard DSP ADPCM format.
It writes coefficients, gain and both predictor histories in big-endian order.
For a count of 14 samples the final sample occupies nibble 15. The pinned C
calculation converts the count to nibble 18, outside an eight-byte frame.
Rust converts the last sample index instead. Confirm the accelerator end
semantics on hardware before claiming parity. Raw nibble input remains open.

## Playback delay

Use configure_delayed for a delay in microseconds. Call prepare_cycle once
per 240-frame cycle with the released voice image. Use a fresh image after
start. An accepted stopped-to-running start arms a one-time delay step. Its first
running preparation consumes one whole cycle if one remains, before the
regular DSP request countdown. A stopped preparation does not consume it.
This follows the pinned C path's separate initialization and request steps.
The service uses integer cycle durations and converts the remainder to output
frames. A rounded delay of 240 frames skips one cycle. A paused running
voice counts down. A stopped voice retains its delay.

The initial-delay parity probes cover 2,500 and 12,500 microseconds at
nominal 48 kHz. This does not certify C's fractional-cycle boundary cases
or physical hardware behavior.

## Streaming

Create a stream with Voices::stream for a configured voice without a loop.
Call Stream::prepare once per released cycle in place of prepare_cycle.
Use the same voice pool and discard the stream before reconfiguration or
slot reuse. Return None from the refill closure when data is unavailable.
The CPU can hold one pending chunk while the DSP owns a published chunk.
Both start words must clear before the service replaces that descriptor.
The next chunk must use the same format. Supply decoder history for ADPCM.

The owner must maintain the physical mapping of each borrowed slice.
The host tests simulate DSP consumption. Cache synchronization, DSP handoff,
stream restart and loop transitions remain open.

## DSP task protocol

Use task::Layout to check the code, work area and two 960-byte output banks.
The PowerPC descriptor uses ogc-dsp. Keep the task pinned and the mapped
allocations resident until the scheduler reports DONE. Serialize callbacks.
Poll each transfer until the final word is acknowledged before starting
another operation. Retain the transfer on timeout. Never retry a sent word.
Mixer::dma returns the output bank or None for silence and the scheduler
action to execute. The PowerPC runtime performs those operations. Hardware
verification remains open.

## PowerPC service

Only the exclusive audio owner can call the unsafe dsp::runtime interface.
Call attach with an IRQ-safe voice service and an optional output callback.
Poll start_dma until initialization completes. Use a deadline and allow
interrupts between attempts. After use, poll retire until it succeeds.
On timeout retain every sample mapping and callback resource. The static task,
work area and output banks remain reserved until the scheduler reports DONE.
Do not reenter service functions from callbacks.

The Wii driver selects 32 or 48 kHz. On GameCube, the DSP DMA clock can
also select 96 kHz; that mode still requires physical output verification.
A Wii does not expose this extended clock through ANSND.
Warm reconfiguration and pre-initialization callback registration remain open.
Mailbox polling has a deadline. The underlying SDK scheduler can still wait
inside task boot or interrupt handling.

## DSP mixer program

The original ANSND DSP assembly retains its zlib license and attribution.
Cargo builds the DSP image from this source with the crate's small Rust
assembler. No preassembled image, C object, or external assembler is
distributed or required by the crate. The target DSP executes its own
instruction set; it does not execute PowerPC Rust or C instructions.
`task::Layout::bundled` binds the generated 32-byte-aligned image.

The supported source uses two passes to resolve instruction word labels
and `equ` constants. Unsupported instructions and invalid operands fail
the build. The assembler tests can run without the SDK or a guest target:

```sh
rustc --edition 2024 --test dsp/assembler.rs -o assembler-tests
./assembler-tests
```

The 1,160 instruction bytes and 24 zero bytes match the reference image
assembled from the pinned upstream source. The padded SHA-256 digest is
`28bdcc1abb9083df745187ad9beac5e1e4823e628d8a2a6590a823f0d442823b`.

The original local contract tracker and recorded build history are in
[ANSND parity history](docs/parity/README.md). Those observations do not
qualify the migrated code for Dolphin or hardware use.
