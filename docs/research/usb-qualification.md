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
