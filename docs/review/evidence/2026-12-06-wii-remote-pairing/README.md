# Wii Remote permanent pairing

Reference: Reborn HBC `b6d3535` and the auxiliary C libogc source
`635e9e0`, notably `wiiuse/wpad.c` (`WPAD_StartPairing`,
`WPAD_Search`, the default SYNC callback and registration) and
`lwbt/bte.c` (one-shot vs periodic LIAC and PIN selection).

The PowerPC WPAD probe ran in Dolphin 2609b with a fresh synthetic NAND,
disposable SD and USB Gecko capture. Probe DOL SHA-256:
`015080833a214e1499b745de647635083856cb46d2e1dd94d6ff89a9ce1d7f1c`.
See the selected checks and final result in [wpad-checks.log](wpad-checks.log).
The adapter-backed guest inquiry-duration check was skipped after Dolphin
rejected periodic inquiry. Permanent inquiry entry/cancel and in-memory
registration records were checked; no actual Remote paired over radio.

The locked `ogc-bt-sync` suite passed 118 tests. New tests cover limited
one-shot inquiry without disconnection or unrelated HID connections,
queuing a SYNC request behind automatic generic discovery, selecting the
console address for the PIN, and adapter-key confirmation and failure.
The normal HBC DOL also booted to the browser and connected Dolphin's
emulated Wii Remote, without a PIN or link-key exchange.

On a physical Wii, first confirm an already registered Remote reconnects.
While it remains connected, tap console SYNC and use SYNC on a second
Remote. Verify the first Remote stays active and that both reconnect after
relaunch. Do not infer that this fixes the previously reported blinking.
