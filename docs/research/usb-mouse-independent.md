# WP4A. Independent USB mouse review

A separate reviewer (mouse_review) traced the unchanged source at
cbc6ed73195873c13b1e72a1600a8fc40885e1cc. This is a static review.
All Rust paths below start at `crates/services/`. M is
`ogc-usb/src/lib.rs`. U is `ogc-usb-sys/src/lib.rs`.

## VERIFIED. Close can wait on its own lock

Trace the PowerPC V5 case with a connected device, a valid host and
a removal registration that is still pending.

1. M 988–996 registers disconnect_cb. U 3272–3282 stores it.
2. Safe mouse::deinit joins the worker. On success it calls cleanup
   inside with_state (M 1158–1182, 831–843, 779–813). The caller holds
   MOUSE_LOCK across close_device.
3. U 1891–1910 calls `ogc-usb-events/src/lib.rs` 223–231. This takes
   the matching registration. U 1178–1184 runs it on the same call stack.
4. M 874–879 calls with_state. M 703–721 spins until the caller releases
   the lock. The caller must first return from the callback.

This is an operational defect under these conditions. A prior removal
can consume the registration and change the path. V5 close does not
wait for the interrupt read in this branch. No V0 conclusion follows.

## VERIFIED. The worker lacks a completion check

| Resource | Acquisition and use | Missing condition |
|---|---|---|
| Worker local MouseTransfer | M 608–616, 1021, 1054–1061 passes raw and the enclosing object to U 3563–3586 | Keep both live through final access, including any U 2562–2602 copy and callback |
| Event | M 845–872 forms a mutable reference even on error and updates event for results of at least three bytes | M 1066–1075 queues and resets after any wake, including failed reads |
| Semaphore | M 1092–1103 creates it. M 724–729 reads the handle under lock and posts outside it | Exclude pending posts before destruction and reuse |
| Session | M 874–885 uses global state without a session identifier | Exclude old callbacks before a new session starts |

Safe init and deinit (M 1081–1158, 1158–1183) require no caller proof.
An accepted read can wait at M 1068. Shutdown sets quit (M 746–759)
and posts before join (M 761–778, `ogc-usb/src/mouse_shutdown.rs` 3–16).
The worker can consume this post, queue an event and return at the next
quit check without a data callback. Disconnect also posts. A negative
submission exits directly. A failed stop preserves global resources
(M 837–841). It cannot extend the lifetime of a returned local.

**INFERRED.** A later copy or callback can then target expired storage.
The static worker stack (M 701, 1125) does not extend the Rust object's
lifetime. A late callback could also affect a new session. The safe API
does not establish its internal lifetime obligations. **UNVERIFIED.**
Actual late access, stale semaphore use and hardware timing. The inline
host stub (U 3542–3557) cannot establish asynchronous exclusion.

**VERIFIED C comparison.** devkitPro/libogc at
635e9e02878dbdc11a5077089e973df33a93fea5, `libogc/usbmouse.c`
94–137, 267–271, 287–312, 327–331 and 359–376 also shares the wake
signal and passes a local event. C allocates the payload separately
and frees it after join and close. This does not prove Rust safety.

## MOUSE-01. Separate corrective work package

Keep this correction independent of Ethernet. Move callback-capable
close outside the state lock. Reserve the closing state first. Test
inline removal with a pending registration and with a consumed one.
Keep request storage alive independently of worker exit. Track the
session and request before submission. Separate stop, change, removal
and data signals. Publish only a valid matching report. Drain callbacks
and semaphore users before destruction. If ownership remains unknown,
retain all affected resources and prevent restart or reuse.

Require deterministic tests for inline and delayed completions, failed
submission, failed join, short reports, shutdown during read, removal,
stale posts and immediate restart. Check that cleanup runs once and
that no callback needs a lock held by its caller. Qualify the actual
service and controller on hardware before release. No fix or hardware
test is part of this review.
