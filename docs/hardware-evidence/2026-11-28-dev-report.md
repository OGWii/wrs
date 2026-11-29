# Physical Wii development report, 2026-11-28

Wiiload uploaded the locked cache and DMA probe from the Mac at
`192.168.2.1` to the Wii at `192.168.2.4`. The report listener at TCP
port 4298 received no connection. The focused development wrapper probe
uses the same reporter and does not run cache or DMA checks.

| Run | Probe variant | Result |
| --- | --- | --- |
| [1795903980-314631000](1795903980-314631000.json) | Cache and DMA probe | No report connection. Upload port returned after 23.4 seconds. |
| [1795904698-862617000](1795904698-862617000.json) | Development wrapper with screen output | No report connection. Upload port returned after 16.8 seconds. |
| [1795904783-435068000](1795904783-435068000.json) | Development wrapper with active network attachment before full initialization | No report connection. Upload port returned after 35.2 seconds. |
| [1795904874-528974000](1795904874-528974000.json) | Original development wrapper with a 25-second deliberate stall | No report connection. Upload port returned after 39.1 seconds. The operator saw the probe screen followed by HBC. |

The operator's photos show the development wrapper screen with
`Entry stage=6 result=0`, `Recovery=1`, and
`report=-2147483648`. The last value is the initial value before the
report worker publishes a result. The second photo shows the Homebrew
Channel after return. The photos do not show which network operation
the worker reached. The active network attachment experiment did not
restore report delivery, so its source change was removed.

Two later runs added report stage values to the screen. The
[45 second run](1795905581-363279000.json) accepted zero report connections.
The upload port returned after 59.1 seconds, and the operator saw HBC.
The [60 second run](1795905888-547898000.json) also accepted zero report
connections. The upload port returned after 83.0 seconds. The operator
saw HBC and supplied a photo with `S1`, `P80000000`, and `E80000000`.
This shows that the worker called `net_init` and had yet to record its
return. Socket creation and report writes occur after that call.

Run 1795906323-682832000 displayed `R1 P80000000 S1 N10 E80000000`.
Stage 10 covers the open of `/dev/net/ncd/manage` and the retry loop for
`IPC_ENOENT`. The photo places the stall before the link status request.
It cannot distinguish an open that did not return from repeated replies
of `IPC_ENOENT`. The next trace assigns separate stages to the retry delay
(17) and the next open (18).

[Run 1795906500-921143000](1795906500-921143000.json) showed stage 17,
which follows an `IPC_ENOENT` reply from the manage open. A later reset
screen showed network stage 20 and report stage 3, with result `-68`.
The reporter requests `(AF_INET, SOCK_STREAM, IPPROTO_TCP)`. The socket
wrapper passes those values to IOS request 15 and returns its result directly.
The IOS error table identifies 68 as `EPROTONOSUPPORT`. This observation
occurred during reset, so it does not establish whether the protocol value
or concurrent shutdown caused the error. The host accepted no connection.

[Run 1795906746-239867000](1795906746-239867000.json) used protocol zero
for its IPv4 stream socket. The reset screen showed network stage 20 and
report stage 9 with result `-51` (IOS `ENOPROTOOPT`). Socket creation
succeeded, and the nonblocking connection path reached the `SO_ERROR`
query, which IOS rejected. The host accepted zero connections. The
follow-up uses blocking connect in the report worker before enabling
nonblocking writes, as the Wii standard TCP backend does.

[Run 1795906884-790831000](1795906884-790831000.json) used blocking
connect with protocol zero. The host received 51 progress records and a
[156-byte final report prefix](1795906884-790831000-partial.wir)
beginning with `WIR2`. The connection reset before the final report
payload arrived. This verifies the connection and progress stream on
hardware. Final report delivery during watchdog recovery remains open.

The operator photos show network retry stage 17 at startup, then
`R3 P00000000 S37 N20 E00000024` during recovery, followed by HBC.
The report worker returned zero and its last send accepted 36 bytes.
The host's partial report shows that successful local sends did not
establish complete delivery before recovery.

### Complete report acknowledgment

The 156-byte prefix was the entire WIR2 header. The header specified
401 log bytes, zero framebuffer bytes, and 36 metrics bytes. The host
expected 593 bytes and received zero of the 437 payload bytes. On the
Wii, the reporter issued all five final writes, then closed its socket.
The exit path waits for the reporter or its finish limit, then shuts
down the IOS subsystems and transfers control to the loader stub.
The trace does not locate the reset within the host or IOS TCP stack.

Pass `--report-ack-v1` as a DOL argument with an updated Wiiload listener.
The development reporter sets WIR2 flag `0x0008` on the final frame.
Wiiload checks the complete frame and the run and build IDs, saves
`report.wir`, and sends `WIA1` on that connection. Progress and checkpoint
frames do not request a reply. For older listeners, omit the DOL option
to use the original frame. The reporter waits up to one second for the
reply within the existing bounded finish path. A missing reply records
`-110` and permits recovery.

The Wiiload CLI test verifies that the exact frame is already in
`report.wir` when the sender reads `WIA1`. The focused Dolphin runner used
the development probe SHA-256
`ad5dacb562b9f6725f722783a1cc8b7dc31562d06a28dcfa0018b853b80a75ec`
and a 10,000 ms watchdog.

| Dolphin case | Application exit | Report result | Caller stub restored |
| --- | ---: | ---: | --- |
| [Normal exit](../dolphin-runs/2026-11-28-dev-report-ack-normal-v3/result.json) | 0 | 0 | Yes |
| [Watchdog exit](../dolphin-runs/2026-11-28-dev-report-ack-watchdog-v3/result.json) | -124 | 0 | Yes |
| [Watchdog with no reply](../dolphin-runs/2026-11-28-dev-report-ack-withheld-v3/result.json) | -124 | -110 | Yes |

Dolphin verification ends at the restored caller stub. The physical
run requires the complete saved report and a confirmed HBC return.

The [physical preflight](2026-11-28-dev-report-ack-preflight.json)
passed Wiiload readiness, then stopped because no EasyCap device was
detected. The launcher exited with status 1 before it queued the DOL.
Physical report delivery, HBC return, and cache and DMA checks remain open.

The revised launcher continued without EasyCap in
[run 1795908630-934321000](1795908630-934321000.json). Wiiload uploaded the
same DOL with a 60-second watchdog. The listener accepted zero report
connections in 125 seconds. The upload port came back after 70.201 seconds
and passed the final readiness check. This run did not reach the final
report exchange. HBC identity and physical report delivery remain open.

### Production Wiiload receiver in Dolphin

The development probe DOL SHA-256 was
`ad5dacb562b9f6725f722783a1cc8b7dc31562d06a28dcfa0018b853b80a75ec`.
The extended recovery runner used the production Wiiload receiver and a
private NAND copy. The [normal exit](../dolphin-runs/2026-11-28-wiiload-normal-e2e/result.json)
saved 649 bytes and returned reporter result 0. The
[watchdog exit](../dolphin-runs/2026-11-28-wiiload-watchdog-e2e2/result.json)
saved a complete failure report and returned reporter result 0.
Both checked run and build identities and restored the caller stub.

The test receiver returned an [invalid acknowledgment](../dolphin-runs/2026-11-28-ack-invalid-e2e/result.json)
and a [partial acknowledgment](../dolphin-runs/2026-11-28-ack-partial-e2e/result.json).
The reporter returned -71 and -110, respectively. The existing
[stalled finish](../dolphin-runs/2026-11-28-finish-wait-e2e/result.json),
[send failure](../dolphin-runs/2026-11-28-report-disconnect-e2e/result.json),
and [legacy normal exit](../dolphin-runs/2026-11-28-return-zero-e2e/result.json)
cases restored the caller stub. Host CLI tests also verified that stale
identity and a failed report write receive no acknowledgment.

The Dolphin runner stops at the restored stub. It does not establish physical
Wii recovery or delivery. `cargo xtask audit-stubs` reports 126 open entries.

The [Dolphin identity rejection run](../dolphin-runs/2026-11-29-wiiload-mismatch/result.json)
used the same DOL and build ID. The production Wiiload listener expected
`other-run` and rejected the complete report from `network-dev-recovery`.
Wiiload exited with code 6 and saved no accepted report. The guest recorded
`-32` when the connection closed without an acknowledgment and restored
the caller stub. The runner removed its private NAND copy.
