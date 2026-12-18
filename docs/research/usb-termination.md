# USB transfer termination and AX88772 discovery

This report extends the [initial audit](ax88772-audit.md). SDK line numbers
use 3e77169ec44f0578b6e49a80070140d0af79dc55. All external code is for
research only. No external implementation or dependency was added.

See the [IOS58 v6176 firmware trace](ios58-v6176-cancel.md) for later evidence.
It supersedes the selector hypothesis below for that VEN build.

## USB-01. What ends a bulk transfer?

**BLOCKED for physical IOS58.** No reviewed source establishes a synchronous
bulk abort barrier. Keep the original request and its storage until the
original completion path ends. A successful cancel reply only ends the
cancel request. Retain the device session through both callbacks. For a
synchronous request, keep the worker and storage until the call returns.

**VERIFIED in the named sources.** These results describe each reference.

| Source | Finding |
|---|---|
| [WiiBrew VEN](https://www.wiibrew.org/wiki//dev/usb/ven), command table 0x10–0x15 | VEN 0x11 uses a 32-byte input. The page marks the endpoint field at byte 8 for verification. It maps cancel to backend 0x10 and bulk to backend 0x14. The page also warns that some devices need resume for device information. A descriptor failure alone cannot establish ETH ownership. |
| [libogc usb.c](https://github.com/devkitPro/libogc/blob/635e9e02878dbdc11a5077089e973df33a93fea5/libogc/usb.c#L1470-L1515), Zlib notice 1–27 | USB_ClearHalt uses V5 command 17 with selectors 0, 1 and 2 for control and interrupts. It ignores the supplied endpoint in this branch. The legacy branch clears the endpoint halt feature. Neither path documents bulk drain. Lines 57–67 and 724–763 distinguish V0 handle close from V5 removal notification. |
| [Dolphin VEN.cpp](https://github.com/dolphin-emu/dolphin/blob/f581ec5f3258156d48ed224b63122c9df48ed803/Source/Core/Core/IOS/USB/USB_VEN/VEN.cpp#L109-L121), lines 43–45 and 109–121 | Command 17 passes byte 8 to CancelTransfer. This differs from the interpretation in the libogc comments. |
| [Dolphin LibusbDevice.cpp](https://github.com/dolphin-emu/dolphin/blob/f581ec5f3258156d48ed224b63122c9df48ed803/Source/Core/Core/IOS/USB/LibusbDevice.cpp#L518-L526), lines 175–184, 372–385, 500–526 | The emulator indexes bulk requests by endpoint. It requests cancellation of the pending set. [libusb cancellation](https://libusb.sourceforge.io/api-1.0/group__libusb__asyncio.html) is asynchronous. At the same revision, OH0/OH0.cpp 41–42 and 87–98 and USBV0.h 34 describe insertion hook cancellation. This is a different operation. Dolphin files use GPL-2.0-or-later. |
| [libogc usbstorage.c](https://github.com/devkitPro/libogc/blob/635e9e02878dbdc11a5077089e973df33a93fea5/libogc/usbstorage.c#L121-L194), Zlib notice | The alarm and request can wake a waiter. Close at 560 does not demonstrate completion. Other local C references use similar async calls. See USB Loader GX e25c4f35 source/usbloader/usbstorage_libogc.c 163, WiiFlow Lite 69c0d4d6 source/devicemounter/usbstorage_libogc.c 167 and RVLoader 76a4c4c2 common/source/usbstorage.c 162. No reuse clearance for those files. |
| [libwiieth function audit](ax88772-audit.md) | asix.c 297–352 uses a persistent receive worker. The close timeout gives no proof that an idle transfer has ended. No independent reproduction is available. |
| [Wii Linux MINI](https://wiki.wii-linux.org/wiki/MINI) and [Linux USB host API](https://docs.kernel.org/driver-api/usb/usb.html) | MINI permits direct hardware access. Linux distinguishes asynchronous usb_unlink_urb from blocking usb_kill_urb. No equivalent IOS58 contract follows from either API. |

**INFERRED.** The actual bulk endpoint address is a candidate selector for
VEN command 17. Do not send that command on this evidence. The original
Nintendo dispatch, scope across interfaces, reply order, DMA stop point and
idle latency remain **UNVERIFIED**. No Nintendo firmware was inspected.

## USB-02. SDK ownership review

Paths below start in `crates/services/` unless specified. Findings are
**VERIFIED** source observations. The audit covers direct calls to the SDK
USB message functions. Separate IPC transports require separate review.

| Path and lines | Required action |
|---|---|
| ogc-usb-sys/src/lib.rs 654–722, 3023–3190, 3797–3909 | V0 data, control and isochronous requests have callback state. Retain it through completion. Do not apply VEN commands to V0. |
| ogc-usb-sys/src/lib.rs 1891–1919, 2562–2600, 2822–2912, 4413–4508 | V5 close handles registrations. Input completion can copy data to caller storage. The directional interrupt helper is unsuitable for arbitrary bulk endpoints. Preserve the watch generation policy described in the initial audit. |
| ogc-usbstorage-sys/src/wii_backend.rs 184–196, 1362–1480, 1525–1610, 2455–2477 and ogc-usbstorage-lifecycle/src/bulk.rs 24–189 | Keep the existing pending timeout and alarm states. Start-stop and reset use tracked controls. Check each caller buffer lifetime separately before migration. A blocked handle alone cannot protect borrowed storage. |
| ogc-controller/src/hardware.rs 206–219, 688–695, 975–1032 | The controller tracks interrupt cancellation separately from read retirement. Reuse that distinction. |
| ogc-usb/src/lib.rs 761–779, 845–869, 1018–1077, 1158–1181 | The mouse worker supplies a local transfer to the interrupt callback. Shutdown posts the worker semaphore before join. **INFERRED risk.** A wake can occur before the data callback. Independently check worker exit and buffer reuse with delayed completion. Do not treat the semaphore as proof. |
| crates/compatibility/wiikeyboard-sys/src/lib.rs 1074 and 1289 | Distinguish an asynchronous removal notification from a synchronous interrupt read. |

## USB-03. Proposed shared contract

Use the current USB event and transport crates. Keep one bounded pool per
session. Serialize reservation and stop. Publish a unique ticket before IPC.
Include the session generation in future callback routing. Reject counter
overflow. Keep the IPC request, vectors, aligned MEM2 storage, destination
and callback context together. Retain 32-byte cache line isolation. Use the
existing cache and copy paths. Never block or allocate in the interrupt path.

1. Stop submissions. Include pending submissions in the drain count.
2. Request cancel only for a verified backend. Track its own request.
3. Drain both original and cancel callbacks. Publish completion after final
   access with release ordering. Acquire before reuse. Handle submission
   rejection separately from a failed request that IOS accepted.
4. On timeout or removal, quarantine outstanding slots. Fail closed on
   exhaustion. Keep the worker, host and callback storage alive.
5. Recover a slot only after matching terminal events. Reject stale events.
6. Close only after drain. Block IOS reload while any ownership is uncertain.

`crates/services/ogc-usb-events/tests/transfer_contract.rs` models these
orders for two slots in one serialized session. It tests both callback
orders, duplicate replies, late completion, stopped submission, exhausted
capacity and generation overflow. This test does not exercise IOS, cache
operations, thread synchronization or a production cancellation API.
Before integration, test synchronous callback during submit, rejection,
stop during submit, callback publication races and repeated session creation.

## AX-01. Physical test order

**BLOCKED.** No physical observations are available. Use the workspace
recovery procedure first. Verify a forced failure with the same watchdog.
The agent report path can start IOS networking. Use it for the active case.
Use independent recording for the inactive case. Confirm service state for
each run. Never classify an unknown state as inactive.

1. Record console, IOS build, loader, AHB access, DOL hash, port, hub,
   adapter label and service state. Record an empty baseline. Expect zero
   candidates and a failed presence check on that control run.
2. Compare an IOS-compatible unit with an unsupported OEM pair. Repeat with
   networking active and inactive. Include original, A, B and C samples.
3. Save list IDs, descriptor replies, bcdDevice, alternate, endpoint address,
   type, packet size, interval and shutdown result. Repeat after reconnect
   and with USB storage active. Record host reuse separately from shutdown.
4. Require a matching descriptor and exactly one valid bulk pair. If a
   descriptor fails, investigate resume separately. Do not reset a device
   to resolve an ambiguous result. Visibility does not confer ownership.

### Separate bulk termination experiment

Keep this experiment disabled until the endpoint selector and exclusive
access have independent evidence. Use an isolated peer and one retained
request. Record issue, stop, cancel submission, both callbacks, byte count,
cache handoff and close with timestamps and ticket IDs. First test a normal
peer wake. Then test idle stop, cancellation and removal in separate runs.
Use a delayed tagged peer frame to identify a read that was still pending.
Preserve storage on silence. Do not reload IOS or reuse a quarantined slot.
A reply after peer traffic cannot prove that cancellation worked.

Pass only with complete request accounting and a repeatable terminal event
for each accepted request. Record high water marks, stale events, outstanding
requests, quarantines, allocations, releases and transfer errors. Test
exhaustion and cable loss during TX. Require 100 clean start and stop cycles,
20 reconnects and 30 minutes of bidirectional traffic with peer checks.
Check concurrent storage data integrity. Require zero unexplained memory
growth. Test reload only after drain. Keep continuous RX and native IP gated.

## AX-02 through AX-05. Portable protocol

**VERIFIED reference layout.** [ASIX asix.h](https://github.com/ASIXElectronics/ax88772c-772b-772a-linux-driver/blob/e87b8576e6fa3accd373cff326850ab0a216df36/asix.h#L524-L571)
defines a packed six-byte header. [asix.c](https://github.com/ASIXElectronics/ax88772c-772b-772a-linux-driver/blob/e87b8576e6fa3accd373cff326850ab0a216df36/asix.c#L3711-L3786)
checks the low 11 bits and rounds the complete record to four bytes.
Use the [revision and command table](ax88772.md) for Linux asix.h 37–71,
MAC sources, MII access, reset and negotiation. Both references are GPL
research sources. The SDK uses independent byte parsing and stricter limits.

Select classic or extended framing explicitly. The extended parser accepts
14–1514 bytes and rejects marked CRC, MII, runt, stripped VLAN and checksum
errors. It ignores padding contents. Verify flag meaning, FCS treatment,
offloads and actual mode with hardware traces. The status mask does not
select C. Check the exact MAC reply length and unicast address. Read MII
words as little endian. A valid value grants no permission to change MII
ownership. No vendor request, reset or bulk transfer runs in discovery.
