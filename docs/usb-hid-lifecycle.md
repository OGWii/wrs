# USB HID ownership and application handoff

The controller manager owns its HID device handles and report slots. A worker
can open and close devices, but it must return every issued job to its manager.
An idle worker does not mean that IOS has completed a report. USB storage and
Bluetooth have separate owners and their own cleanup.

For an application that uses the external hotplug worker:

1. Call `pause_usb_hotplug(true)` to stop opening devices. Discard incoming
   discovery samples during shutdown. Keep collecting and dispatching worker
   jobs so existing operations can finish.
2. Poll `shutdown_usb_hid()` with a deadline. `Ok(false)` means shutdown is
   pending. An error means that ownership may remain; keep the manager and
   worker alive. `Ok(true)` means its report slots are idle, its handles are
   closed, and its bus token is released.
3. Stop and join the worker only after step 2 succeeds. If handoff is refused,
   call `resume_usb_hid()` and resume discovery. A retired slot cannot be
   reused before pending callbacks finish and the handle closes.

For IOS USB V5 devices, the manager can request interrupt-IN cancellation
after output drains. IOS must complete both the cancellation and the pending
read. On a backend without that cancellation operation, a read must complete
normally or return an error before handoff can proceed.

This contract applies to the controller manager's HID resources. It does not
deinitialize shared USB services, transfer a controller session to the next
program, or change a Bluetooth bond.

Host tests exercise the report and cancellation state machines. The Wii target
check verifies integration builds. Real-Wii acceptance still needs a V5 pad
with an idle read, a pad with active output, a legacy device, and removal
during shutdown. Confirm that the next application starts only after cleanup
and that HBC recovers input when launch is refused.

## IOS V5 device discovery

The SDK serializes host initialization and teardown. An overlapping lifecycle
call returns `IPC_EQUEUEFULL`. Initialization attempts both supported hosts
and returns the first error. Code that needs only HID can read the detected
HID host independently of vendor initialization.

A device-list error is not an empty list. Keep the last valid list until a
new snapshot succeeds. A discovery poll can submit one asynchronous retry
for a terminal watcher failure. It does not resubmit a request that is still
pending, close a healthy peer host, or return a partial combined list as
successful. A successful snapshot clears only that host's watcher failure.

The device-change request retains its DMA buffer until its own completion.
After teardown, do not reuse the buffer until that completion arrives. A
rejected close submission retains the descriptor for retry. A negative close
reply prevents host reuse in the same process because descriptor ownership is
uncertain.

Test physical recovery separately from emulated application launch. In a
controlled Wii run, confirm the first valid sample after a watcher failure,
that the other host keeps operating, and that stale completions do not
publish data for a restarted host.
