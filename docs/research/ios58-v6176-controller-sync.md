# IOS58 v6176 controller synchronization

## USB-04. Evidence boundary

**Decision.** Keep bulk cancellation disabled in the SDK. The firmware has
a separate EHCI descriptor cleanup path. The original reply and the cancel
reply do not certify that this path ran or that the payload is idle.

Use the [firmware identity and offset convention](ios58-v6176-cancel.md).
The source is the installed Wii title 000000010000003a, version 6176.
The module hashes match the stock list. The Nintendo signature chain is
unverified. This is static analysis. It supplies no physical timing result.

Recheck the TMD SHA-256, resolve the 36-byte content records through the
shared content map and compare sizes and SHA-1 before decoding. For this
study, LLVM 23.1.7 decoded the big-endian ARM words from the executable
LOAD segments. Use hexadecimal offsets relative to those segments, including
for jump tables. The following SHA-256 values matched the initial trace.

| Index | Module | File base | Virtual base | SHA-256 |
|---|---|---|---|---|
| 1 | EHCI | 128 | 138c0000 | 08f50ac8c5783209c4ef74bd9f9a6e3bda99cc8a5040e05c78fd256b01cff39d |
| 4 | OHCI0 | 128 | 138a0000 | 531ebb185842755fb73aa72617dcd43d2d84450cb4c22211ac766229f58a3f44 |
| 16 | USB_VEN | 108 | 13664000 | d216467a7e054c9c3b29ca7a1adab820b25f8db54a9b99afb02f14336b102ac9 |

**VERIFIED** below means an instruction or specification requirement.
**INFERRED** identifies the hardware interpretation of the observed layout.
**UNVERIFIED** No applicable Wii silicon erratum or evidence of complete
conformance to either specification was established. Do not transfer
workarounds from an unrelated host controller.

## USB-05. EHCI

Use [Intel EHCI revision 1.0](https://www.intel.com/content/dam/www/public/us/en/documents/technical-specifications/ehci-specification-for-usb.pdf),
sections 2.3.1–2.3.3 for operational registers, chapter 3 for qTD and QH
layout, section 4.8.2 for asynchronous unlink and chapter 4 for overlay
execution (PDF pages 59, 82–83 and 91–94). A queue head (QH) describes
the endpoint. A queue element transfer descriptor (qTD) describes work.
The QH overlay contains current transfer state. The packet is a separate
memory object.

| Location | VERIFIED operation | INFERRED meaning and limit |
|---|---|---|
| 12d0–1334, 1500–154c | Select a matching endpoint. For the non-isochronous path call 585c, 2580 and 5888. The pair uses a queue at context +76. | A software lock can serialize list edits. It does not stop DMA. The 1000 timer argument at 1504 precedes the edit. |
| 202c–20bc, 216c–2190 | Read words +12 and +24 through the endpoint pointer at +4. Convert byte order. Write ARM word 0x40000000 at +24. Select +12 or +16 using old bits 6 and 7. | The layout matches QH current qTD, next qTD and token. In little-endian controller order the write sets Halted and clears Active. A later clear Active value can reflect this software write. |
| 20c0–2148 | Follow aligned pointers and modify descriptor +8. Pass the descriptor to 575c. At a request boundary call 5e5c with -1. | The software can reply during the walk. This does not wait for a later interrupt. |
| 575c–57b4 | Append a pointer and generation to the list at context +92. Allocation failure returns -5. At 2128–2138 execution continues without a result check. | The stored pointer comes from the descriptor walk. The failure path gives no reclamation proof. |
| 214c–2168, 57b8–57f8, 261c–2630 | Increment the word at 138ca910. Set bit 5 at register base +8 and bit 6 at +0. Return. | These match interrupt enable for async advance and the async advance doorbell. Issuing the request differs from observing the acknowledgement. |
| 2690–2704, 57fc–5858 | Read status at +4, call 5a28, test bit 5, call 57fc when set and write status back at 26ec. Walk from context +88. Stop at the current generation or an empty entry. Pass older pointers and nodes to 56c4 and 56b0. | This matches interrupt-driven deferred descriptor release. Both helpers reach 5584 and syscall 1a. The literals at 57b4, 57f8 and 5858 point to the same counter. No payload pointer is proven to be protected by this list. |
| 2594–2608, 1fd8–2028 | After the walk, poll byte +24 bit 7 at most ten times. Call 15a0 with 10 on a busy iteration. Rewrite +12 through +44 without checking a timeout status. | This matches overlay Active. It is neither USBSTS bit 5 (advance) nor bit 15 (asynchronous schedule status). No successful poll is required for cancel success. |

**VERIFIED specification limit.** Section 4.8.2 ties safe reuse of removed
queue heads to synchronization after unlink. A controller may cache schedule
references. A running schedule, a doorbell write and a completed advance
are distinct observations. The trace shows overlay edits. It does not
establish that the QH was unlinked or that schedule disable completed.
Do not apply a removed-QH guarantee to a payload in a linked QH.

**BLOCKED** The data reply can precede the doorbell. The cancel path does
not explicitly join the observed interrupt cleanup. A controller could
finish before the replies. The trace cannot require that order. Establish
whether an in-flight transaction can still update the overlay or payload
after the software halt. Check delayed interrupts, repeated doorbells,
concurrent normal completion and descriptor allocation failure. A ten-sample
loop gives no wall-clock bound on queue waits or interrupt delivery.

## USB-06. OHCI0

Use [OpenHCI revision 1.0a](https://www.cs.usfca.edu/~cruse/cs698s10/hcir1_0a.pdf),
section 5.2.8.4 (printed page 74), section 6.4.4 (PDF page 113) and
section 7.2.7 (PDF page 134). For a running endpoint the cancellation
procedure sets Skip and waits for the next start of frame (SOF) before
queue modification. A halted queue has a separate condition. The controller
can already be servicing the endpoint when Skip is set.

| Location | VERIFIED operation | INFERRED meaning and limit |
|---|---|---|
| 39bc–3a20, 3b90–3ba0, 0b30–0b84 | Find the endpoint. Call 403c then 1014 on the pointer at endpoint +8. Return zero after the helper. | The cancel result does not distinguish the reason for leaving the walk. |
| 403c–40ac | Convert the first descriptor word, set bit 14, convert back, store and flush 16 bytes. Call 0048 with 1000. | The bit matches ED Skip. The delay appears intended to cross a frame. |
| 0048–00c8 | Call timer restart, receive and stop. A failed restart bypasses receive. The caller continues without checking the wait result. | A requested 1000 microseconds does not demonstrate that SOF occurred or that the controller was running. |
| 1014–1158, 2700–2730 | Compare converted tail and head, mask low bits and check pointer alignment and range. Advance head, flush, free via 2694 and decrement outstanding work. At zero call 0ef8. | The endpoint descriptor (ED) and transfer descriptors (TDs) have separate lifetimes. Invalid pointer and empty queue can both end processing. |
| 11f0–1224, 1270–1310, 1590–15b0 | Check bit 1 of status and enable at +12 and +16. Load the word at +132 of the structure referenced by context +4. Follow links at +8. Calls to 115c can enter 0ef8. | These match WritebackDoneHead, the HCCA done pointer and TD links. A TD can leave the endpoint queue before software consumes the done list. |

**BLOCKED** Establish exclusion between cancellation and done-list
processing. Confirm the current ED, frame progression, completion of bus
writes and handling of an already retired TD. No explicit SOF observation,
current-ED check or join with done-list processing was identified in the
cancel sequence. This does not prove a late access or a firmware defect.

## USB-07. Cache and bus operations

**VERIFIED** Decode syscall numbers from the ARM stubs. The names below
use the [IOS syscall reference](https://www.wiibrew.org/wiki/IOS/Syscalls).
The mapping of bus device numbers to physical masters remains **UNVERIFIED**.

| EHCI / OHCI0 offsets | Syscall | Observed use |
|---|---|---|
| 777c / 541c, 775c / 53fc, 7784 / 5424 | 12, 0e, 13 | Restart timer, receive message, stop timer. EHCI 15ec–161c also skips receive on restart error. |
| 7864 / 5504 and 786c / 550c | 2f and 30 | AHB flush and provisional read-buffer invalidation. EHCI 1ff0–2000 uses 6 then 0. 25f4–2600 uses 1 then 6. OHCI0 0b40–0b78 uses context bytes +94 and +93. |
| 78ec / 558c | 40 | Bulk submit at 505c–5064 and 460c–4614 flushes the supplied range. OHCI0 also flushes descriptor updates at 4090, 10d8 and 1148. |
| 78e4 / 5584 | 3f | The completion branches at 59f8–5a20 and 0fe0–1008 can invalidate the payload before reply. The negative-result branches at 59f4 and 0fdc can bypass this operation. |

**BLOCKED** Cache operations order visibility of data. They do not by
themselves prove that a bus master cannot write again. Verify the IOS
kernel implementations and controller-specific bus ordering before relying
on them as a release barrier. See the [SDK contract](ios58-v6176-ownership.md).

### Kernel cross-check

**VERIFIED** Boot content ID 23, index 18, 168920 bytes, matches TMD SHA-1
`2d0239d07180ca98bf51f5f2de1aa9d13e96e5a8`. SHA-256 is
`fe546d94a5d856f05814829cb7d96a3dde5e53c697c9e64cab84d676a4044d90`.
The ELF starts at file offset 594. Map kernel code at file offset 1f52c
to ffff0000. For data at ffff93d0 use file offset 288f4. Use the program
headers for each segment. The code displacement does not apply to that table.

The vector at +4 selects ffff1f24. ARM offsets 1f4c–1fa0 extract the
syscall number and dispatch through the table at ffff93d0 (literal 2418).
Entries for 2f, 30, 3f and 40 are ffff5cc9, ffff5ce5, ffff5be1 and
ffff5c51. Clear bit zero and decode Thumb halfwords. At the interworking
stubs 8780–87a4 switch back to ARM for the branches at stub +4.

- 5bc4–5bdc rounds a range to 32-byte lines. 5be0–5c46 and 5c50–5c98
  select the range or whole-cache path at a 0x4000-byte threshold.
  ARM 2460–2484 uses CP15 c7,c6,1 and c7,c10,1 with 32-byte steps.
  2488–24b4 includes whole-cache operations and c7,c10,4.
- 3f calls 6740 with 0. 40 calls 6684 with 1 after the write-buffer
  operation. 2f and 30 call the same two helpers in reverse order of
  association (2f to 6684 and 30 to 6740), using the caller's bus ID.
- 6684–670e uses tables ffff9248 and ffff927c. IDs 1 and 6 select
  masks 1 and 4 respectively. It writes a halfword, compares a readback
  through 6664, and has a bounded mismatch path to 7454. 6740–6758
  calls 642c for the supplied ID and also for zero if the ID is nonzero.
  No endpoint or transfer identity is passed to these helpers.

**INFERRED** The CP15 operations support cache invalidation, cleaning and
write-buffer drain. The bus handshake may order prior writes. Its effect
on *future* transactions from a prefetched descriptor is **UNVERIFIED**.
Do not treat the bound as proof that the operation failed or succeeded.
