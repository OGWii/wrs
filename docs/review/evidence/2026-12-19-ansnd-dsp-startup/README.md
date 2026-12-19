# ANSND DSP cold startup

Pinned C libansnd `2143d0bc8b6c4d2f67fdb2ebad8246ed97f3afd7`
uses its linked DSP mixer and 8,192-byte work area
(`src/ansndlib.c:321–334`). In the INIT callback it sends
`FACE3333`, physical work, physical bank 0, physical bank 1, then
`FACE4444`. It waits after each write, including the last one
(`:663–680`). The DSP reads the three addresses after `FACE3333`
(`src/dspmixer.s:727–736`). Reading the input mailbox low half consumes
a word. The restart handler raises a request interrupt; it does not
mix an output bank (`:313–317,760–767,828–832`).

Production Rust attachment invokes `Layout::initialize` and
`Transfer::poll` from the DSP initialization callback. It waits
for an idle mailbox before each write and completes only after
the DSP consumes the last word. The host tests cover a busy mailbox,
retained progress and no replay. Rust bounds the software polling
interval and retains the transfer on timeout. Unlike the C initializer
(`src/ansndlib.c:819–837`), Rust keeps audio DMA off until the
caller starts it after initialization.

## Dolphin execution

The Wii and GameCube attachment probes ran with the Dolphin NoGUI
2609b LLE interpreter in private headless profiles. The
[trace decoder](../../../../probes/ansnd-active-count/dsp_startup_trace.py)
checks the DSP-side mailbox reads between the INIT and restart request
interrupts. The real voice and audio callbacks independently identify
the three buffers. The decoder accounts for the mailbox busy bit in
the high half. It requires the DSP to consume each expected word in
order, then raise the restart request, once per attachment. The
[decoder tests](../../../../probes/ansnd-active-count/test_dsp_startup_trace.py)
check both capture byte orders and reject malformed or misordered input.

| Target | Complete handshakes | Existing guest fields | Ordered consumed words (busy bit removed from addresses) |
| --- | ---: | ---: | --- |
| Wii | 5 | 35 | `face3333 00047220 00049220 000495e0 face4444` |
| GameCube | 3 | 28 | `face3333 0003b740 0003d740 0003db00 face4444` |

The decoder compares against callback addresses from each matching
ELF/DOL run, not the example addresses in this table. The verifiers
reconvert the ELF and check an exact match with the loaded DOL.
Fixture DOL SHA-256: Wii
`268fbde94d9a3efe33c300e13f2cfb26fc9a115028b35a7646e7fa37f1b0dacb`;
GameCube
`c121f4283a930a77ea71867267298b549b7ad0bd1c9dcb359d3298605006a296`.

Use the [Wii build and verifier](../2026-12-19-ansnd-active-count/README.md#wii-dolphin)
with the current checkout. Use the [GameCube build and verifier](../2026-12-19-ansnd-attach-registered/README.md#gamecube-dolphin)
with the current fixture and the verifier in its repository location.
Use the pinned debugger support specified in those reports. Use WRS
`1b5db46e6c2c23e48c8f8a462c7695423c035d2e` for the earlier,
unmodified attachment fixtures and their original hashes.

This test does not show the CPU polling return instant from the DSP
trace alone. The shared host tests cover that completion boundary.
No production implementation changed. No native C executable or
physical console ran. Exact C/Rust PCM output, forced mailbox timeout
in Dolphin, and physical hardware verification stay open.
