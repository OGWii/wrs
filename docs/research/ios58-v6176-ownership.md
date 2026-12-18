# IOS58 v6176 USB ownership contract

This proposal uses the [controller trace](ios58-v6176-controller-sync.md)
and the [VEN dispatch trace](ios58-v6176-cancel.md). SDK paths and lines
use eb91018f. The only executable changes are host tests. Production
cancellation, the mouse driver and Ethernet transport remain unchanged.

## USB-08. Service selection

**VERIFIED** USB_HID content ID and index 14, 11632 bytes, has TMD and
measured SHA-1 `5d0825cadab073a6594449cb370c66d153ca11c2` and SHA-256
`2ce8f26bea5a1054bb6755f23362015eb85a5e23b8cc37d19952a1ea6885ba90`.
See the [stock list, line 19](https://github.com/Aurelio92/RVLoader/blob/76a4c4c2925d209a4ae4ab0108dd7ee7a2f01f01/installer/IOSlists/stock/IOS58.txt#L19).
Use the same TMD and ARM method as the VEN trace. Add the hexadecimal
offsets below to virtual 13658000 or file 108.

| Service | Command 17 byte 8 | Original reply | Payload release |
|---|---|---|---|
| VEN | Exact endpoint address including direction | Conditional backend path | BLOCKED |
| HID | 0 control, 1 interrupt IN, 2 interrupt OUT | Local matching list or backend processing | BLOCKED |
| V0 | Outside this V5 contract | UNVERIFIED here | BLOCKED |

**VERIFIED HID path.** Dispatch 0118, 0168 and 016c selects 1588.
1598–1608 checks the address above 0x10000000, 32-byte alignment,
32 input bytes, zero output pointer and size, device lookup and allocation.
Invalid requests can return -4. The device word comes from record +8.

- 0e54–0ed4 compares endpoint attributes with 3. The signed address byte
  at descriptor +2 selects the IN or OUT copy. The saved addresses go to
  device +29 and +30. 1444–1454 selects +29 for direction word zero and
  +30 otherwise on interrupt submission.
- 1618–16ac translates selector 1 to +29 and 2 to +30. Selector 0 writes
  zero. Do not pass a raw VEN address to HID. Other selector values bypass
  these assignments. No supported translation was established for them.
- 1a50–1ac8 checks pending control requests. 1acc–1b54 checks interrupt
  command 19, device identity and direction. A matching local entry can
  receive -7022 at 1b48 and have its saved request cleared at 1b50
  **before** the backend call. Do not assume that this entry reached DMA.
- 163c–1654 sends backend command 16 with eight input bytes via 11e4.
  1208 selects the backend from the device word. 1220 calls 273c
  (IoctlAsync). The negative submission branch at 1240 queues the result.
  10d4–10f0 forwards a saved result via 274c (ResourceReply). A local
  reply and the cancel operation have distinct lifetimes.

**SDK effect.** In `crates/services/ogc-usb-sys/src/v5_layout.rs` 25–30,
103–111 and 128–139, the existing byte 1 selector is correct for HID IN.
For VEN it selects address 0x01, which can be an OUT endpoint. The host
test in `src/lib.rs` 4413–4418 checks ID form. It does not establish
selector compatibility. The helper at 4465–4498 accepts both V5 hosts.
The direct controller caller in `crates/services/ogc-controller/src/hardware.rs`
206–219, 476 and 1005 requests HID devices. The normal V5 list path
at USB sys 4562–4576 excludes VEN for that class. No erroneous physical
controller cancellation was reproduced. Keep the separate V5 handle
release check at controller lines 328–336 independent of cancel capability.

## USB-09 and USB-11. Proposed contract

Use the existing shared USB event and transport code. Keep service
selection private. For future VEN calls require a live descriptor address
and exclusive endpoint ownership. For HID use the direction selector.
Reject unsupported services. Never infer a per-request hardware cancel
from an endpoint operation. Stop submissions to the affected endpoint
and resolve in-progress submissions before cancellation.

**VERIFIED SDK paths.** U means `crates/services/ogc-usb-sys/src/lib.rs`.
I means `crates/core/ogc-ipc/src/lib.rs`.

| Stage | IN | OUT |
|---|---|---|
| Reserve, U 2822–2888 | Preserve the writable destination. Copy initial bytes to private storage if needed. | Preserve the source and any private copy. Forbid mutation during transfer. |
| Submit, I 710–779 and 894–933 | Flush the vectors and transfer range. Publish physical addresses. | Flush the source before publishing. Keep the header and both vectors live. |
| Controller access | Controller can write. IOS can update descriptors. | Controller can read. Do not repurpose the source. |
| Reply, I 2019–2114 | Restore addresses and invalidate affected ranges. | Preserve the source until final device and software access ends. |
| Finish, U 2562–2602 | Invalidate and copy back the requested length on a completed read, including error replies. Then call the client. | Call the client. Both paths free owned storage and the message after callback return. |

The direct path requires a valid MEM2 range and complete aligned 32-byte
lines. Otherwise a nonempty transfer that passes initial validation can use
a private buffer (layout lines 8–22). The USB message points to the caller
even when IOS receives a private address. A caller-side quarantine cannot
keep a private buffer alive after U frees it. Any future retention must
cover the allocation owner **before** copy-back or free. A client callback
cannot impose this condition after the fact. Gate safe data access as well
as reclamation. A negative data result does not imply that copy-back was
skipped. Validate actual count before exposing received bytes.

**Separate evidence.** I 1385–1417, 1580–1610 and 1921–1990 can prepare
local cancellation completions for replacement or unsent work. Record
their origin. A synthetic callback cannot establish controller retirement.
Do not use IOS reload to recover an unresolved slot.

### Resource rules for future production work

1. Reserve a bounded slot under the submission gate. Use a session
   generation and a unique ticket. Do not wrap either identifier.
   Preserve a reservation during inline completion. Return capacity on
   proven non-submission. Quarantine ambiguous submission.
2. Stop new work before endpoint cancellation. Keep the cancel IPC and
   all affected peers accounted for. Track the original reply and each
   cancel reply separately. A failed cancel never releases the data slot.
3. Require independent evidence of controller retirement and final IOS
   access before the final cache handoff. Require reply processing and
   callback exit before reuse. These are facts to prove. Do not invent a
   Broadway notification. Accept a combined barrier only with a documented
   proof covering the exact backend and path.
4. Keep raw pointers inside the transport. Own DMA and callback storage
   for the entire operation, including abandoned requests. Do not rely on
   a borrowed future's destructor. Isolate cache lines. Publish final
   callback state with release ordering and acquire it on the worker.
   Never wait, free or initiate shutdown in an interrupt callback.
5. On timeout or removal, retain unresolved resources and reject work on
   exhaustion. Accept only matching late evidence. Permit normal slot
   reuse while other transfers run. Close only after stop, drain and watch
   retirement. Require every IOS client to drain before planned reload.

**VERIFIED host model only.** The tests in
`crates/services/ogc-usb-events/tests/transfer_contract.rs` enumerate
3360 valid orders after both submissions are accepted. They interleave
two reply, callback entry and exit sequences with two independent release
events and a final cache event. This tests reclamation. It does not authorize
a real callback to consume payload before cache handoff. Separate tests
cover inline completion, rejection, uncertainty, late events, capacity,
stale generations, peer cancellation, removal and close. The model uses
two slots and serialized events. It does not test actual concurrent memory
ordering, IOS, internal allocation or hardware. USB-10 remains open in
the [mouse review](../review/libusb.md).

## USB-12 and AX-06. Physical qualification design

**BLOCKED** No hardware result is claimed. Use the existing
[discovery order and acceptance thresholds](usb-termination.md) and
workspace recovery procedure. Verify the adapter, actual IOS build,
controller path and exclusive access first. Keep reports independent of the
adapter. Discovery can precede termination experiments. A descriptor match
alone grants no permission to reset, claim or program an adapter.

Use a separate approved probe with retained storage. First establish
normal completion with a peer frame. Then compare idle cancel, delayed peer
wake, no pending transfer, racing normal completion, removal and repeated
shutdown. Add same-endpoint peers and independent IN and OUT only after
the single-request case passes. Repeat for each available controller and
record unavailable paths. Do not free, overwrite or inspect live DMA buffers
to look for corruption.

Record run and DOL identity, backend, endpoint, generation, ticket, time,
submission results, both reply sources and results, callback entry and exit,
controller evidence, cache operations, last independently observable payload
change and disposition. Use external observation or mark the last access
unknown. Stop on unresolved ownership. Preserve logs, quarantine and block
reload. Require a controller argument and repeatable physical results.
Silence, stable sentinel bytes and elapsed time cannot establish release.

**AX-07 design constraint.** A future ASIX session owns its endpoint pair,
bounded transfer pool and link state. It uses the shared contract, the
portable codec and raw Ethernet frames. Keep the existing IOS socket path.
Do not enable continuous RX or introduce an IP dependency. Require
independent review, physical qualification and explicit production approval.
