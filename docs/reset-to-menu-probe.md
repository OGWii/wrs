# Reset to System Menu diagnostic DOL

`reset_to_menu_probe` is a small application that initializes the system and
console, sends the existing Wiiload diagnostic report, then calls the production
`ogc_system::reset_system(SYS_RETURNTOMENU, 0, 0)` path. It has no HBC browser,
app scan, controller service, or file log. It uses `ProbeLoggerOptions::disabled`
so the logger does not open SD, USB, or NAND files.

The report proves DOL entry and initialization. It states that reset completion
is unconfirmed. After the report returns, including a report failure, the DOL
requests the System Menu reset. A reset that unexpectedly returns records a
failure and stops; it does not return through the HBC reload stub.

The shared report helper has a new `summary_before_explicit_exit` entry point.
It sends the normal summary while leaving exit selection to this DOL. This
prevents an upload's `--restart-after-probe` argument from returning to HBC
before the DOL can request the System Menu. Other probes keep the existing
`summary` behavior.

Build from the SDK checkout:

```sh
cargo xtask build-dol ogc-system-probe --bin reset_to_menu_probe \
  --probe-features agent-report \
  --output target/xtask/probes-agent/reset_to_menu_probe.dol
```

This probe requests a System Menu reset and is not a routine hardware
diagnostic. Follow the workspace `DEVELOPER.md`
before any physical attempt. Use the shared Wii probe launcher through
signed-in Terminal if that guide's readiness and recovery requirements are
met. Verify that the run options agree with the probe's explicit exit. An
upload result does not verify that the System Menu loaded.

## Evidence, 2026-10-18

The built DOL is 402,624 bytes. SHA-256:
`cc314d089a038baf16ffbca388b1098be7a0062ea3a06b9d3c3316eb7c0a4d09`.

An isolated Dolphin run showed DOL entry, the explicit System Menu reset
request, the production reset callbacks, and return-to-menu result -4100 in
an empty test NAND. This is evidence of reaching the reset API, not of the
System Menu loading. The log is in the test profile:
`[temporary Dolphin profile]/Logs/dolphin.log`.
No Wiiload report identity was supplied in this direct emulator boot, so the
network report was not validated in that run.

The real-Wii attempt used run ID `1792331594-309782000`. Its report listener
opened on the Mac, but the Wii refused TCP port 4299 throughout the five-second
readiness wait. No data was uploaded; DOL entry and reset were not tested on
the Wii. Use the original run ID when looking up the receipt.

At the time, the source audit passed. The completeness audit stopped at
stale implementation evidence for `mp3player-sys::init`.

### Reference Wiiload retry through Terminal

The probe was retried through the devkitPro reference sender after launching the
`.command` file in signed-in Terminal. The attempted DOL was
`target/xtask/probes-agent/reset_to_menu_probe.dol` (SHA-256
`cc314d089a038baf16ffbca388b1098be7a0062ea3a06b9d3c3316eb7c0a4d09`).
Reference Wiiload returned status 1 with `Connection refused` on TCP 4299.
No DOL data was transferred. The original output files were named
`send-reset-reference.status` and `send-reset-reference.log`.
