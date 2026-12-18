# WP4B and WP4E. Shared USB API audit

Use the [ownership specification](../architecture/usb-transfer-ownership.md).
Source baseline cbc6ed73195873c13b1e72a1600a8fc40885e1cc.
Paths start at crates/. U is services/ogc-usb-sys/src/lib.rs.
I is core/ogc-ipc/src/lib.rs. This is a static review of the listed
paths. It is not a certification of every service or unsafe caller.

## VERIFIED. Allocation and completion

| Path | Source and effect |
|---|---|
| V5 direct | services/ogc-usb-sys/src/v5_layout.rs 9–22 checks alignment, physical MEM2 bounds and full 32-byte lines. The caller owns the actual payload. |
| V5 private | U 2822–2888 allocates a zeroed message and, if necessary, private storage. Failure of the second allocation frees the first. The initial copy includes IN. The message retains both pointers, callback, context, header and vectors. |
| IPC | I 713–836 validates and allocates the request and temporary address backup. It flushes ranges and publishes converted addresses. The backup is local to submission. See I 2019–2114 for reply processing and core/ogc-ipc/src/async_completion.rs 6–53 for deferred dispatch. |
| Proven local rejection | I 1843–1859 and 2633–2682 reject capacity failures before queue publication. I 816–835 restores vectors on failure. U 2889–2900 finishes without copy or client callback. No controller event is necessary for this case. |
| Synchronous return | U 2901–2909 sets completed even for a negative return. Local failure and service error cannot be distinguished by this flag. |
| Asynchronous callback | U 2597–2602 sets completed. U 2562–2596 invalidates the requested IN range and copies the entire private range before callback, then frees private storage and message. This includes negative results. |
| Local completion | I 1385–1417, 1580–1610 and 1921–1990 require separate checks for unsent and replaced work. Trace publication before accepting a synthetic result. |

**INFERRED.** Full copy can restore old destination bytes or include
partial data. The initial copy precludes an assumption that the tail
is zero. The copy alone does not prove corruption. **UNVERIFIED.**
No general guarantee covers direct reuse, private release or validity
of the whole input range. Review the synchronous failure origin before
any cache operation. Do not apply this two-vector analysis to the
separate control, isochronous or legacy submission paths (U 2787,
3107, 3178, 3878). Their release guarantees remain UNVERIFIED.

## Safe callers and existing consumers

- **VERIFIED.** services/ogc-usb/src/lib.rs 267–338 and 382–458 use
  unsafe raw transfers. I 713 requires an unsafe caller. Safe
  report_descriptor at 199–208 lends a slice synchronously. It cannot
  require the caller to retain it after return. **UNVERIFIED.** Prove
  terminal access on all control returns before relying on this API.
- **VERIFIED.** The [independent mouse review](usb-mouse-independent.md)
  establishes a conditional lock cycle and a missing completion check.
  Keep MOUSE-01 separate. **INFERRED.** A late callback can outlive
  worker storage. No physical memory violation was observed.
- **VERIFIED.** services/ogc-controller/src/hardware.rs 109–131,
  203–222 and 1022–1060 use indexed report slots and separate read
  and cancellation state. Preserve both completion paths and device
  identity. See usb_hid.rs 172 for report limits. **UNVERIFIED.**
  Stable slots do not control U's private buffer. Test retirement,
  repeated hotplug and pending writes with HID selectors only.
- **VERIFIED.** compatibility/wiikeyboard-sys/src/lib.rs 220,
  867–869, 906–916, 1280–1306 and 1438–1453 use one mutable device.
  Safe scan holds a mutable reference across the synchronous read.
  Disconnect and the polling worker can also obtain it. A nonnegative
  result leads to parsing eight bytes without a full-count check.
  **INFERRED.** Concurrent safe scans or disconnect can violate
  exclusive access. **UNVERIFIED.** Confirm callback exclusion and
  count convention. Review serialization and short reports separately.
- **VERIFIED.** services/ogc-usbstorage-sys/src/lib.rs 78–96 and
  451–501 distinguish unsafe PowerPC block calls from host stubs.
  src/wii_backend.rs 1431–1454, 1525–1650 and 1744–1797 use separate
  control, alarm and completion state. Data uses dev.buffer before
  any additional USB staging. Read copy limits a positive count and
  checks the expected length. **UNVERIFIED.** A timeout cannot certify
  reuse of that buffer or the handle. Test alarm failure, late reply,
  close, remount and short data independently.
- **VERIFIED API gap.** I 104, 3900–3952 and 1227–1242 plus
  core/ogc-ipc/src/async_completion.rs 3 show safe open_file_async
  accepts an unsafe callback and arbitrary context. It copies the path,
  then calls the callback with the original context on completion.
  Safe code can supply a function with extra safety requirements that
  the API cannot enforce. This differs from unsafe IOS_OpenAsync at
  3577–3589. Review the signature and owned context independently.
  This open path is separate from USB vector submission.

## Host model and transport choice

The model in services/ogc-usb-events/tests/transfer_contract.rs tests
separate retirement, service, cache, callback and generation facts.
Receive tests inject four evidence combinations and seven count cases
on each route. The direct case checks the permitted prefix length.
The private case also checks destination bytes. Pool tests cover
uncertainty, shutdown during callback, stale identity and serial overflow.
These tests model a proposed policy. They do not run production DMA,
prove a real evidence mapping or model concurrent CPU memory ordering.

Prefer an individual transfer first if its ordinary completion is proven
and its no-reply path retains every resource. A synchronous worker can
remain blocked and must retain its stack and context. A bounded transport
pool limits memory use only if it owns the actual allocations and admission
stops at capacity. Session storage delays release. Permanent quarantine
can exhaust capacity. Neither proves eventual termination. Use asynchronous
receive only after its applicable shutdown path passes qualification.

## Verification record

**VERIFIED host only.** Tracked run weetoolz-check-8xp7bmbp passed
310 tests in 11 suites with zero failures and zero ignored tests.
Run cargo test --offline --locked with one -p option for each package
ogc-usb-events, ogc-usbstorage-lifecycle, ogc-asix, ogc-ethernet and
xtask. The earlier wider host run weetoolz-check-dnfjk7rv failed to
compile PowerPC-only dependencies and reported a missing alloc reference
in ogc-network-sys. Do not count those consumers as host-tested.
Inventory check weetoolz-check-homozkc0 passed with 3883 entries.
No PowerPC build, emulator run or physical run occurred in this phase.

## WP9–WP12. Host regression results

**VERIFIED host.** Base fd341b6b8 with this change. Run the five packages
above plus ogc-alloc. Tracked check weetoolz-check-p095n8e3 passed 367
tests in 14 suites. No failures or ignored tests. The first combined
run failed the inventory test after cache source lines moved. The revised
inventory points to the same public functions. Existing hardware records
do not qualify the new edge cases.

- In ogc-usb-events/tests/transport_helpers.rs the real EventState
  returns one pending removal on close. A nonblocking mutex check in
  the callback fails with the caller lock held and succeeds after
  release. A second close returns no callback. This reproduces the lock
  dependency without running the PowerPC spin loop. See the separate
  [mouse correction](usb-mouse-independent.md). The production defect
  remains open. Review close outside the lock separately from outstanding
  interrupt storage. A worker join establishes neither callback exit nor
  final controller access.
- The same harness runs the actual IPC DMA, deferred completion, raw
  vector, V5 layout and worker stop helpers. Check 1025 heap lengths and
  12416 address and length pairs across MEM1 and MEM2. The arena test in
  ogc-alloc repeats message and payload allocation 300 times, including
  100 second-allocation failures. Free capacity returns to baseline.
  This exercises the arena. IOS descriptor heap accounting on a Wii
  remains UNVERIFIED.
- The transfer_contract.rs model rejects invalid slot indices, duplicate
  replies and mismatched ticket identities while another request is live.
  It separates wakeups from report completion and checks mouse report
  lengths against a four-byte fixture. The production IPC address check
  at ogc-ipc/src/lib.rs 1994–2025 cannot by itself distinguish successive
  requests at the same address. Do not reuse an address while a late
  reply can still arrive. No new production identity check was added.

### Cache range correction

**VERIFIED source and host.** Original libogc 635e9e02878dbdc11a5077089e973df33a93fea5
tuxedo/cache.c 8–29 rounds an exclusive end. Its header gc/ogc/cache.h
109–119 requires aligned invalidation. In the previous Rust helper,
offset 1 and length 0 selected one line. The last address and length 1
caused debug subtraction overflow. Both host tests failed before the fix.
The new ogc-cache/src/range.rs checks the last included byte. An empty
or wrapping range issues no line operations. Callers must still validate
addresses and isolate complete lines. An invalid range cannot establish
successful cache maintenance. The test compares 32800 cases with a
line intersection count and checks four address limit cases.

**VERIFIED PowerPC build only.** The standalone probe ELF disassembly
contains dcbi, dcbf, icbi, sync and isync. No dcbst was identified in
that linked image. Source ogc-cache/src/lib.rs uses dcbst for stores
and dcbf for flushes. The synchronized variants call sync. The
invalidation helper uses dcbi. Instruction presence cannot establish
device visibility, adjacent data preservation or hardware execution.
