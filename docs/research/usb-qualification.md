# WP4F and WP4G. Physical qualification record

## Discovery

**VERIFIED local artifact.** The existing ax88772_probe.dol is 714816
bytes. SHA-256 is f4da8ba5ba2d82c18dc3d11fee17bb581915c59e942faa614678b9315a275224.
At cbc6ed73, probes/ogc-system-probe/src/ax88772_probe.rs 4–41
enables pages, activity and named steps. Lines 42 onward inspect
descriptors. The cached host path and fresh initialization are separate
cases. Reporting uses IOS networking.

**BLOCKED physical execution.** No confirmed adapter, current Wii
readiness or matching recovery qualification was available. No upload.
Before upload verify the workspace hardware procedure, recovery proof,
HBC readiness, capture and report identity. Record console, IOS version,
adapter markings, VID, PID, bcdDevice, host state, class, interface,
endpoint direction, type and packet size. Repeat after reattachment.
Require matching descriptor records and a usable bulk pair for a discovery
pass. This cannot establish interface access. Use independent reporting
for a network-inactive run.

## Related implementation

**VERIFIED source only.** [Wii-Ethernet-Patcher](https://github.com/urbanshadow/Wii-Ethernet-Patcher/blob/5f53343bdf4d1b559415714f20ba17b8117f2077/source/main.c#L34-L76)
uses device lists and labels PID 772B with bcdDevice 0002 as C.
Its [B/C study](https://github.com/urbanshadow/Wii-Ethernet-Patcher/blob/5f53343bdf4d1b559415714f20ba17b8117f2077/source/patch_772bc.c#L1-L42)
identifies receive control and reset clock selection as comparison points.
**UNVERIFIED** as general revision tests. Compare with known hardware.
The project modifies vWii IOS and calls net_init (main.c 238).
No project license was identified. Use as a research lead only.
Retain original IOS USB services, independent frame access and the
existing IOS networking option. No firmware changes are required by
this design. See the [Ethernet architecture](ax88772.md).

## Controlled transfer procedure, design only

**BLOCKED execution.** Require a reviewed ownership mapping and a way
to retain all resources on missing evidence, including private USB
allocations. Require an approved recovery procedure that cannot reclaim
live storage. Do not use reload to recover an unresolved transfer.

1. Record the qualification identity from the [specification](../architecture/usb-transfer-ownership.md).
   Use one request first. Record allocation identities, timestamps,
   submission origin, both replies, callback entry and exit, cache
   operations, count, copy and final release. Mark unobservable events
   unknown. Use a peer with known payloads. Check contents only after
   access is permitted.
2. Test normal full, short and zero reads and individual writes. Check
   direct and private routes, alignment limits and adjacent sentinel
   bytes. Require exact valid prefixes, unchanged unrelated storage
   and no early reuse. Check errors and rejection separately.
3. After separate approval test active and queued cancel, timeout,
   removal, cable loss during TX and reconnect. Stop on uncertain
   ownership. Retain the entire affected group. A clean log alone
   cannot prove that DMA stopped.
4. Check simultaneous controller, mouse, keyboard and storage operation.
   Exercise pool exhaustion and repeated start and stop. Compare live,
   freed and retained counts and free memory. Require no stale callback,
   unexplained loss or unresolved allocation for a clean shutdown.
   Test reload only after all clients drain.
5. For later Ethernet qualification retain 30 minutes of bidirectional
   traffic and 20 reconnect cycles per applicable configuration. Record
   errors, sequence gaps and resource peaks with IOS networking active
   and inactive. These are preliminary thresholds. No such run occurred.

## WP8 and WP15. Standalone SD baseline

**VERIFIED files only.** Keep the earlier reporting build separate. The
standalone application uses no agent report. Both ZIP files are in the
WeeToolz directory. Install only one apps/ax88772-probe directory at a
time. Each contains boot.dol and meta.xml. Record the DOL hash.

| ZIP | Build | Bytes | DOL SHA-256 |
|---|---|---:|---|
| AX88772-SD.zip | fd341b6b8 | 479904 | 0cc8bc74f2f6d33104f27440311eb81c58d15ab9b68467f92579dbe9bc318b49 |
| AX88772-SD-5ba70440.zip | fd341b6b8 with WP10 cache change, weetoolz-check-zrqn_heo | 441632 | 5ba704407ca6bf640069e52f4740f686954f08d9329423ee9a2e9789bdf94ff7 |

Build with cargo xtask build-ax88772-sd. Both archives passed CRC,
XML, section bounds and entry checks. Entry 0x80004000 is in text.
The size change has no established cause. Do not combine run records.

**VERIFIED source.** probes/ogc-system-probe/src/ax88772_probe.rs
4–40 uses a cached vendor list or initializes and stops VEN. Only
the second case checks shutdown. Lines 42 onward inspect candidates.
The application sends no Ethernet frame. The standalone entry in
src/lib.rs waits 1800 video intervals after the summary. This wait
cannot recover a blocked operation. The metadata requests no IOS reload.
Verify the actual IOS separately.

**BLOCKED physical runs.** No confirmed recovery qualification for this
build or observed console state. Before a run, follow the workspace
hardware guide. Use one build for three HBC launches without an adapter.
For each run record the console, IOS, DOL hash, USB devices, network state,
host path, list result, count, candidate status, applicable shutdown,
screen evidence, return to HBC and subsequent launch. A list error fails
the test. Other USB devices can make the count positive. Require no
Ethernet candidate and a successful list read on all three runs.

Repeat with keyboard, mouse, idle storage and combined devices. Verify
each peripheral after exit. Keep storage read-only. Repeat with networking
active and inactive. With an adapter, follow Discovery above. Check IDs
and endpoints again after reconnection. Record interface access separately.
No cable is needed to read descriptors. Stop on a hang or unexpected loss
of a device. Keep the capture and investigate before another run.
