# IOS58 v6176 USB endpoint cancellation

This report updates the [USB termination study](usb-termination.md) for
one Wii firmware version. It covers USB_VEN, EHCI and OHCI0. It excludes
USB_HID, V0, custom IOS and other builds. No hardware test ran.

See the later [controller and kernel trace](ios58-v6176-controller-sync.md)
and [HID and VEN comparison](ios58-v6176-ownership.md).

## Decision

| Event | Evidence | SDK decision |
|---|---|---|
| IOS accepts the cancel request | **VERIFIED in code.** VEN submits a separate asynchronous operation. A matching backend endpoint can return zero. | Track submission and the cancel reply separately. Zero does not count completed transfers. |
| The original transfer completes | **VERIFIED conditional path.** Each backend can issue a separate reply for a queued bulk request before it replies to cancel. | Require the original terminal reply. Never infer callback delivery or order from cancel success. |
| IOS and the controller release the buffer | **BLOCKED.** The observed paths do not prove the last DMA access. Software can also access the buffer during completion. | Retain all storage through both completions and final callback access. Do not enable bulk cancellation or continuous RX on this evidence. |

## Identify the firmware

**VERIFIED against local metadata and stock hashes.** The source was a local
Wii title installed in a Dolphin user directory. The files contain Starlet
ARM executables. No Dolphin emulation code supplied these results.
The title metadata file is `title/00000001/0000003a/content/title.tmd`.
Its SHA-256 is `010ade26a0d961f92039feeeb88cb715fa9ff69ea9c9569aaad271a512c4ceb7`.
It has 1168 bytes. Read the title ID at 0x18c, version at 0x1dc and count
at 0x1de in big-endian order. They give 000000010000003a, 6176 and 19.
The 36-byte records start at 0x1e4. Resolve shared content by SHA-1 in
`shared1/content.map`. Local file names can differ across installations.

| Module | Index and ID (decimal) | Bytes | TMD SHA-1 and measured SHA-1 | Measured SHA-256 |
|---|---:|---:|---|---|
| EHCI | 1 | 34940 | `c61bc14acff2387ccf1fce7a0aaac2c70e91c42b` | `08f50ac8c5783209c4ef74bd9f9a6e3bda99cc8a5040e05c78fd256b01cff39d` |
| OHCI0 | 4 | 23712 | `0bc631bed4205f18a005950fc746a53cd4e7307b` | `531ebb185842755fb73aa72617dcd43d2d84450cb4c22211ac766229f58a3f44` |
| USB_VEN | 16 | 10676 | `d3c23a172aff837805f4e6b2db1372ae936ce4ed` | `d216467a7e054c9c3b29ca7a1adab820b25f8db54a9b99afb02f14336b102ac9` |

The embedded module labels give 09/09/09 at 03:42:24, 03:42:33 and
03:43:06 respectively. The sizes and hashes also match the
[RVLoader stock list](https://github.com/Aurelio92/RVLoader/blob/76a4c4c2925d209a4ae4ab0108dd7ee7a2f01f01/installer/IOSlists/stock/IOS58.txt#L2-L21),
lines 2, 7 and 21. This check identifies stock module contents.
**UNVERIFIED** Nintendo signature chain and acquisition history. Do not
distribute the firmware. This report contains observations only.

## Reproduce the static trace

Use the executable ELF LOAD segment. Add each hexadecimal offset below
to the indicated base. Use ARM state and big-endian words. The analysis
used LLVM 23.1.7 ELF headers and its ARM disassembler. Reverse each four-byte
instruction for the little-endian decoder. Read table entries in original
byte order. For a direct ARM branch add the signed displacement to PC + 8,
where PC here means the instruction address. Do not decode tables as code.

| Module | Virtual base | File base | Cancel table entry | Target offset |
|---|---|---|---|---|
| USB_VEN | 13664000 | 108 | 0168 | 016c |
| EHCI | 138c0000 | 128 | 1000 | 12d0 |
| OHCI0 | 138a0000 | 128 | 379c | 39bc |

Use the [IOS syscall table](https://www.wiibrew.org/wiki/IOS/Syscalls)
for syscall 0x28 (IoctlAsync) and 0x2a (ResourceReply). VEN calls these
at offsets 2380 and 2390. EHCI and OHCI0 use the same reply instruction
at 783c and 54dc. Compare the [VEN command table](https://wiibrew.org/wiki//dev/usb/ven)
with the field widths below. Offsets refer to these exact module hashes.

## Event 1. Submit and reply to cancel

**VERIFIED in USB_VEN.** Dispatch 0110–011c selects command 17 decimal.
016c calls 1558. The checks at 1568–15cc require an input address above
0x10000000, 32-byte alignment, 32 input bytes, zero output pointer and
zero output length. Lookup and request allocation must succeed. The error
path at 1580–1588 replies with -4.

At 15d0–1608 VEN saves the caller request at context +32. It puts the
backend device word at +36. It copies exactly one byte from input +8 to
backend input +4. The backend command is 16 decimal with eight input bytes.
11cc–1234 submits it asynchronously. A negative submission result takes a
local message path. At 10bc–10d8 the reply loop retrieves the saved request
and result, releases the context and calls ResourceReply for that request.

**VERIFIED endpoint comparison.** Bulk command 21 uses a different context.
01dc–0204 and 149c–1550 copy the bulk endpoint from input +18 to backend
input +4 for command 20. The cancel path preserves all eight bits, including
direction. The two lookups use the same address field.

| Backend | Cancel lookup | Bulk lookup | Address of first endpoint byte for device index d |
|---|---|---|---|
| EHCI | 12d0–1334 | 10cc–10d4, 0e04–0e7c, 5010–5070, 1b00–1b64 | 0x138d2d80 + 592 × d, stride 36 |
| OHCI0 | 39bc–3a20 | 38d0–38d8, 35f8–3670, 45b8–4620, 0634–0698 | 0x138ab15c + 352 × d, stride 20 |

Cancel scans slots 0 through 15. Bulk lookup starts at 1. Invalid device
or no matching byte gives -4. The EHCI non-isochronous path at 1500–154c
and OHCI0 path at 3b90–3ba0 set the cancel result to zero after the helper
returns. Neither checks a count of completed requests. **INFERRED** Treat
the scope as the endpoint queue. No per-transfer identifier selects a read.

## Event 2. Original transfer reply

**VERIFIED conditional control flow.** For bulk submissions the caller
passes -1 in the fourth stack argument at EHCI 0e6c–0e7c or OHCI0
3660–3670. The request stores that value at +44 (EHCI 50f4–5108) or
+32 (OHCI0 465c–4668). This selects the IPC reply branch below.

- EHCI 1538 calls 2580. At 2594 the helper calls 202c. The descriptor
  walk at 20c0–2148 tests the request boundary at 210c–2138. On a match,
  2140 calls 5e5c with -1. The tail branch at 5e88 reaches 5914.
  At 592c–5934 and 59d0–5a08 a negative completion argument and a
  nonnegative stored result select -7022. The original request receives
  a ResourceReply at 5a08. Other conditions can preserve an earlier error.
- OHCI0 3b98 calls 0b84, which branches to 0b30. The walk at 1014–1100
  decrements the request count at 10c0–10cc. At zero it calls 0ef8 with
  -1. The corresponding test at 0f0c–0f14 and 0fb8–0ff0 can also select
  -7022. The original request receives a ResourceReply at 0ff0.

Both paths compute -7022 as the complement of 6976 minus 45. This is a
conditional backend result. Do not require it for every race. A descriptor
can be absent or a normal completion can win. A backend call to ResourceReply
does not prove successful delivery to Broadway. The VEN reply loop handles
each saved request separately. **UNVERIFIED** Delivery order and maximum
latency on a Wii.

## Event 3. Last access to memory

**VERIFIED ordering.** EHCI can issue the data reply inside 202c before
the call at 2160 to 57b8. That helper sets controller bits at 57dc–57ec.
Only after 202c returns does 25a0 call 1fd8. At 2000–2024 the loop tests
bit 7 of byte +24 and exits after at most ten iterations even if the bit
remains set. It returns no checked timeout status. The caller rewrites
queue state at 25a4–2600. Cancel success does not certify a clear poll.

OHCI0 sets bit 14 of the converted descriptor word at 403c–4080. It
calls helpers at 4090–40a4 before 0b68 starts the descriptor walk.
The walk can stop at 10a4–10b4. Success at 3b9c does not report why it
stopped. **INFERRED** These steps are consistent with controller queue
retirement. They do not establish a hardware fence for payload memory.

**BLOCKED** Neither path proves that all controller writes, internal IOS
access and SDK copy-back have stopped at either reply. This is an evidence
limit. It does not establish that a late DMA write actually occurs.

## SDK effect and physical gate

At SDK b44bf2e0, `crates/services/ogc-usb-sys/src/v5_layout.rs` 25–30
sets byte 8 to 0x01. `crates/services/ogc-usb-sys/src/lib.rs` 4413–4418
and 4465–4498 select a V5 host. On VEN, 0x01 cannot match 0x81. It can
select a different endpoint if 0x01 exists. Review VEN callers separately
from HID. Do not change the existing helper from this report alone.

Keep the [physical test gates](usb-termination.md). Record submission,
cancel reply, original reply, callback exit and cache handoff separately.
Use an isolated endpoint and retained storage. Compare idle, peer wake,
normal completion before cancel, removal and repeated shutdown on EHCI and
OHCI0 where available. Verify the actual backend. A full-speed device
behind a hub alone does not identify the controller. Record the last
observable payload change independently. Silence or a stable sentinel
cannot prove the absence of later DMA. Require a controller synchronization
argument and physical verification before approving a release barrier.
