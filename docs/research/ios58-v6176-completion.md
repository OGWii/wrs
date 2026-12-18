# WP4C and WP4D. Original Wii IOS58 v6176 completion

## Identity and method

**VERIFIED, static.** Rechecked title 000000010000003a version 6176.
TMD SHA-256 is 010ade26a0d961f92039feeeb88cb715fa9ff69ea9c9569aaad271a512c4ceb7.
Resolved shared records 1, 4 and 16. Sizes and SHA-1 matched the TMD.
SHA-256 matched all three rows in the [controller inventory](ios58-v6176-controller-sync.md#usb-04-evidence-boundary).
REA with Ghidra identified the EHCI ARM ELF and matched its hash.
Decoded the big-endian ARM words with LLVM. Use hexadecimal executable
segment offsets and decimal field offsets below. The signature chain
and physical controller behavior remain UNVERIFIED. No IOS code is included.

## EHCI

**VERIFIED instructions.** Follow the request with both +36 and +40 zero.
The [VEN trace](ios58-v6176-cancel.md) identifies the bulk entry.
At 505c–5064 the flush uses r10 and r7. At 511c–5140 the request stores
these at +12 and +16, clears +8, +36 and +40 and sets +28. See +32
at 5158 and 51f8, list insertion 5208 and submission 521c.

1. At 5a28–5a68 the scan takes the lock, calls the bus helpers and
   reads the list at +68. At 5b10–5b18 it selects 5c10.
2. At 5c10–5c44 a null first pointer leads directly to 5ac4.
   Otherwise the scan reads descriptor +8. A set ARM bit 31 skips
   this request. At 5cac–5cdc it compares against request +32 and
   follows the converted link with its low five bits clear.
3. At 5ce0–5d64 the second walk adds descriptor +36 minus the
   converted 15-bit residual to request +8. It calls 5618 for each
   visited descriptor. The helper branches to 5584. The boundary
   check uses descriptor +32 and its owner's +32. At 5ac4–5adc the
   code calls 58b0 then 5914 with r2 zero.
4. At 5c48–5ca8 masks 0x20, 0x10, 0x40, 0x08 and 0x04 can select
   errors. At 5e20–5e38 the code stores the error and calls 2580.
   This calls 202c at 2594 and 1fd8 at 25a0. See the
   [cancel walk](ios58-v6176-controller-sync.md#usb-05-ehci).
5. At 59d0–5a20 a negative third argument with a nonnegative saved
   result sets -7022 and skips invalidation. An already negative
   saved result can still reach 78e4 with +12 and +16 if +16 is
   nonzero. The reply call is 783c at 5a08. Cleanup follows at 5950.
   The +44 positive path at 592c–594c uses different dispatch.

**INFERRED.** The bit matches qTD Active in controller byte order.
The ordinary scan has stronger evidence of completed work than the
software halt during cancellation. The residual calculation can give
a short count. An error can enter the same endpoint cleanup as cancel.
A negative result alone cannot identify the cache path.

**UNVERIFIED.** Establish chain integrity, short-packet alternate links,
the null-first case, the last payload write relative to token writeback
and the service return to Broadway. The scan does not itself establish
a need for async advance on every normal completion. Apply the EHCI
requirements in the linked study separately to unlink and completion.

## OHCI0

**VERIFIED instructions.** Flush 460c–4614 uses r9 and r4. Request
fields +12 and +16 receive them at 4684–4688. Follow the
[done list](ios58-v6176-controller-sync.md#usb-06-ohci0) to 13b8.
The code loads descriptor +32, decrements request +4 and converts
the descriptor word and link. Follow the bit-16-clear case at 140c.

- At 1410–1414 a zero high nibble selects the count path. At
  1418–1478 a nonzero length at +36 contributes that length if the
  converted +4 is zero. Otherwise the contribution subtracts the
  remaining span through +12 inclusive. At 147c–1484 a zero request
  count selects 15a4 and the call to 115c at 15ac.
- A nonzero high nibble selects 1330–1388. This path can store an
  error, calls 403c and checks the remaining count. Zero selects 1590
  and the call at 159c. At 115c–1194 the bus calls precede the branch
  to 0ef8. At 0fd0–1008 the paths can skip or perform invalidation
  before the call to 54dc. Compare cancellation at 1014 separately.

**INFERRED.** The done list and count provide a candidate completion
condition for ordinary general descriptors. The error branch shares
the Skip helper. **UNVERIFIED.** Check pending done entries against
removal, outstanding endpoint work, residuals across page boundaries
and final data visibility. Do not infer a frame transition from a timer.

## Decision

**BLOCKED** for release based solely on either controller's reply in
the examined VEN bulk paths. Neither trace establishes the entire
payload handoff. Track success, short, zero, stall, other error, active
cancel, queued cancel and removal separately. Do not apply these
findings to HID, V0, OHCI1, another IOS build or vWii. No physical
observations were made.

## WP13. EHCI normal reply and request cleanup

**VERIFIED static, 2026-12-18.** Rechecked the version and TMD digest
above. Matched sizes, TMD SHA-1 and the three SHA-256 values in the
[controller inventory](ios58-v6176-controller-sync.md#usb-04-evidence-boundary).
Read original installed content. No emulator execution. Use EHCI file
base 0x128. Decode ARM words separately from Thumb halfwords and literals.
For ARM relative branches add 8 to the instruction offset before the
signed displacement.

- At 5c10–5c1c a null request field +28 reaches 5ac4 without the
  descriptor token test. At 5cac–5cdc a matching last descriptor
  selects 5ce0. A masked zero link also reaches 5ce0. The first walk
  does not require a match in that case. The second walk at 5ce0–5d64
  can exit on a match or on zero. Do not infer a complete chain from
  the reply.
- The call at 5acc reaches 58b0. This helper updates the head at +68,
  tail at +72 or predecessor link at +24 for a matched request. It can
  also return without a match. This is software list maintenance.
- At 5adc the call reaches 5914 with r2 zero. Follow the ordinary
  branch with +44 nonpositive. At 5a08 the reply call reaches 783c.
  On return 5a0c branches to 5950. For zero fields +48, +36 and +40,
  5974–5980 pass the request, zero and 60 to 7cc8. Its literal at
  7cd4 selects Thumb entry 74cc. At 5988 another call reaches 56f0.

**INFERRED.** The Thumb helper looks like a byte fill. These arguments
indicate cleanup of the internal request record after the reply call.
This does not show later access to the Broadway payload. The reply call
and receipt of a reply on Broadway are separate observations.

| IOS58 v6176 path | Evidence for release | Qualification |
|---|---|---|
| VEN EHCI bulk IN and OUT, full count | Inactive token interpretation and list walk | UNVERIFIED final payload access in each direction |
| Same paths, short or zero count | Residual calculation or empty walk | UNVERIFIED alternate links and termination |
| Same paths, stall or other error | Error cleanup can enter endpoint cancellation | UNVERIFIED per error |
| Same paths, queued or active cancel | Separate replies and deferred cleanup | BLOCKED for reuse from replies alone |
| Same paths, removal or missing reply | No established end of access | BLOCKED for reuse |
| VEN OHCI0 general descriptors | Done list and remaining count above | UNVERIFIED independently |
| HID interrupt, V0 and other firmware | Outside this trace | UNVERIFIED |

Apply each row separately to direct and private payloads. A proven
local rejection before publication needs no controller release.
For an accepted request keep the actual allocation until all applicable
conditions in the [ownership specification](../architecture/usb-transfer-ownership.md)
hold. No physical evidence or new cancellation operation follows.
