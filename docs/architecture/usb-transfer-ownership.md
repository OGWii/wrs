# USB transfer ownership

This specification applies to shared SDK transports and their clients.
It defines requirements. It does not certify an implementation.

## Scope of evidence

Identify the firmware build, service, controller, endpoint type, direction,
direct or private allocation, synchronous or asynchronous API, and terminal
path. Record the device session, request and allocation generation. Bind all
evidence to that identity. Do not transfer a result to a different path.
A gap for one controller does not block a separately qualified controller.

Use VERIFIED for direct evidence, INFERRED for an interpretation,
UNVERIFIED for an open question and BLOCKED for a missing prerequisite.
Record source revision and lines, module hashes and offsets, or a hardware
run ID as applicable. Separate source inspection, firmware instructions,
host tests and physical observations.

## Access and release

Reserve stable storage and callback capacity before publication. Check
range addition, sizes, vector counts, alignment and exclusive cache lines.
Install the request identity before a callback can run. Prepare caches
for the transfer direction before publication. Order writes before the
device can read them. Treat publication as possible until rejection is
proven. Prevent conflicting CPU access, including through aliases.

| Resource | First permitted access after publication | Release or reuse condition |
|---|---|---|
| Direct IN payload | End controller writes and service access. Complete the receive cache handoff. | Finish all CPU readers and callbacks that use it. |
| Direct OUT payload | Keep bytes stable through the last controller and service read. | End all references and required cache work before mutation or release. |
| Private DMA allocation | Apply the same direction rules to the actual allocation. | Finish any copy and all users of the private range. Retaining the client buffer cannot replace this step. |
| Application destination | Reserve exclusive writable storage through any delayed copy. | Finish or irrevocably exclude copy and all callbacks that refer to it. |
| Staged OUT source | Finish the input copy. | Prove that no later code uses the original pointer. Otherwise retain it. |
| IPC request and USB message | Permit only protocol operations until the service returns ownership. | End queue, dispatcher, submitter and callback access. Track the cancel message separately. |
| Vectors, header and address backup | Keep published addresses stable. Restore only after rejection or the applicable return of ownership. | End service and local traversal. Keep each embedded object within its parent's lifetime. |
| Callback context, worker and notification objects | Ensure exclusive access or synchronization before callback entry. | Exclude new entries and wait for active callbacks, deferred posts and worker users to finish. |
| Service descriptors | The service must order its own edits with controller access. | Require evidence for payload access separately from descriptor reuse. |

Where allocations overlap, apply all conditions. A transport may retain
the group longer. A callback can report status early only if it cannot
expose data or cause early reuse. Do not hold a lock across a call that
can invoke a callback that needs that lock.

## Completion rules

1. Stop new work atomically with reservation. Resolve submissions in
   progress. Account for inline completion before submission returns.
2. On proven pre-publication rejection, undo local changes and release
   only local resources. Retain ambiguous submissions. Do not treat a
   negative return as proof of rejection.
3. For full, short, zero and failed completions, identify the origin of
   the result. Establish the final controller and service access for
   each affected resource. A verified reply can establish both facts.
   A separate notification is necessary only if the path requires it.
4. Track cancel acceptance, the original terminal event and the last
   access independently. Account for endpoint peers and any cancel
   callbacks. A failed cancel leaves the original obligation in place.
5. On removal, timeout or shutdown, stop submissions and drain known
   users. A wake, close, worker join, local completion or elapsed time
   alone cannot discharge a device obligation. Reject stale identities.
6. Retain unresolved storage and its dependencies in quarantine. Stop
   admission at capacity. Do not wrap identities, recycle on timeout or
   use reload to clear uncertainty. Close and reload only after all
   affected clients, watches and services satisfy their obligations.

## Three independent decisions

- **Memory safety.** Require the access and lifetime conditions above.
  A safe Rust API must enforce them even on early return, forgotten
  handles and concurrent shutdown. Do not rely on Drop to preserve a
  caller borrow. Keep unsafe conversion of addresses, DMA allocation,
  cache operations, IPC and callback dispatch inside audited boundaries.
  Document pointer validity, aliasing and final access at each boundary.
- **Received data.** Establish the service's count convention. Check it
  against the request, actual allocation, destination and protocol.
  Expose only the initialized prefix. A zero count gives no bytes.
  Withhold data on error or invalid count unless a separately verified
  partial result contract applies. Do not parse stale destination bytes.
- **Reliability.** Check bounded admission, shutdown progress, error
  reporting and reconnect behavior independently. Safe retention can
  still leave a device unavailable.

## Evidence and executable checks

See the [SDK audit](../research/usb-shared-audit.md),
[mouse review](../research/usb-mouse-independent.md),
[platform study](../research/ios58-v6176-completion.md) and
[qualification procedure](../research/usb-qualification.md).
The [host model](../../crates/services/ogc-usb-events/tests/transfer_contract.rs)
checks policy with supplied facts. It cannot observe DMA.
