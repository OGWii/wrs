# SDK source parity, 2026-12-16

Reviewed behavior against the local C libogc source. These are scoped SDK
fixes, not changes to the HBC, Nintendont, or YAWM applications.

- **GX spotlight angle.** C `GX_InitLightSpot` computes the degree-to-radian
  conversion with a double-precision Pi, then rounds to a float. Rust now
  rounds at the same point. The GX host suite passed nine tests. At 88
  degrees, an extracted C reference and the Rust conversion replay matched
  the tested flat-spot coefficient bit for bit. A focused Dolphin DOL
  also checked all three coefficients through the production API. This is
  not a physical graphics result.
- **ISO9660 directory change.** C `_ISO9660_chdir_r` returns `ENOENT`
  when its directory cannot be read. Rust could report success without
  reading the root. A standalone Dolphin fixture first reproduced success
  on a failed read, then verified `ENOENT` and recovery with the same
  synthetic image after the fix. Existing non-directory and pointer
  checks remain in place. The in-tree runtime probe has a corresponding
  regression. No optical drive was tested.
- **WPAD speaker streams.** C `WPAD_SendStreamData` returns `NOT_READY`
  before initialization and after shutdown. For a valid channel with no
  speaker to service, it returns success without transferring a stream.
  Rust now reproduces these valid-input results and still rejects null
  or empty input. A private Dolphin guest checked the valid request before
  initialization, with an empty channel after initialization, and after
  shutdown. Actual audio on a physical Wii Remote was not tested.

## Follow-up: reserve alarm storage at creation

C embeds a `KTickTask` in the alarm object and allocates that object in
`SYS_CreateAlarm`. Arming an existing alarm does not allocate. Rust now
reserves its scheduler node at creation and keeps the node until removal.
Cancel and one-shot expiry unlink the node without releasing it. Periodic
alarms update the node before invoking the callback. The generic timer
recycle list does not contain alarm-owned nodes.

The focused PowerPC DOL used the production SYS entry points. It denied
LWP workspace allocations after successful creation. The baseline rejected
all three arm requests and attempted three allocations. The candidate made
zero allocation attempts, delivered the one-shot and periodic callbacks with
their correct handle and argument, stopped callbacks on cancel, re-armed
the alarm, and removed it. The in-tree `runtime_probe` also checks a batch
of eight alarms under allocation pressure. It passed its PowerPC build check.
An independent source review compared the scheduler paths with C. Real Wii
verification of this change remains open. Invalid and stale handles are
rejected rather than dereferenced.

## Follow-up: WPAD event buffer registration

C `WPAD_SetEventBufs` resets queue state and saves the caller pointer
and capacity. It does not write to the buffer during registration.
Rust now has the same behavior for a valid buffer. Its existing guards
for null pointers and zero capacity remain in place.

In a private Dolphin profile, the baseline overwrote a sentinel before
any controller event arrived. The candidate kept the sentinel, reported
an empty queue, then put a synthetic A-button event in the registered
slot and returned it on read. No physical Wii Remote was tested.

## Follow-up: GX medium distance attenuation

C `GX_InitLightDistAttn` calculates the medium-mode numerator and
denominators independently before division. Rust now keeps the same
single-precision operation order. At distance 3.0 and brightness 0.1,
the old PowerPC DOL differed from the C fixture in two coefficient bits.
The fixed DOL matched all three C-derived values in Dolphin:
`3f800000 3fbfffff 3effffff`. The in-tree video probe retains this
test vector. Real Wii graphics remain unverified by this test.
