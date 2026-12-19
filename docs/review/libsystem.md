# libsystem Review

Status: static comparison completed for `ogc-system` and `ogc-system-sys` against `C-sources/libogc/libogc/system.c` and `C-sources/libogc/gc/ogc/system.h`.

## LWP workspace handoff, 2026-12-16

Independent review is open. Compare C libogc 635e9e02 in
`libogc/lwp_wkspace.c`, `gc/ogc/lwp_wkspace.h` and `libogc/system.c`
with `ogc-system-sys::initialize_lwp_workspace`. The allocator now owns
one 32-byte aligned BSS array. The initialization step does not clear live
storage or move the Arena1 lower bound. The linker includes the reservation
in the BSS end address used by low-memory initialization.

Keep the 512 KiB capacity as a Rust extension. The C array is 64 KiB.
Each default std worker needs a 128 KiB stack plus overhead. Check the
PowerPC link layout, argument storage and concurrent worker cleanup.
The LWP guest probe checks the live region. The std thread probe checks
worker creation, join and cleanup. Check nonempty loader arguments and
physical Wii behavior separately.

## Confirmed mismatches

No confirmed behavioral or public ABI/layout mismatch was found in the paths reviewed. The matched paths include early `SYS_Init` ordering and IPL guards (`system.c:967-997`; `startup_plan.rs`), `SYS_PreMain` ordering (`system.c:999-1015`; `sys_pre_main_with_operations` in `ogc-system-sys/src/lib.rs`), main-loop conditions (`system.c:230-249`), exit routing (`system.c:251-265`), reset cleanup and platform terminal actions (`system.c:1040-1157`), arena allocation and bounds (`system.c:1185-1316`), framebuffer allocation size (`system.c:1347`; Rust `sys_allocate_framebuffer`), SRAM configuration accessors (`system.c:1508-1732`), and the exposed C structure layouts in `system.h` and `ogc-system-sys/src/lib.rs`.

## Uncertain differences

- The Rust crate models `TimeSpec.tv_sec` as `i64` and `tv_nsec` as `i32` (`ogc-system-sys/src/lib.rs:712-715`). The C API takes `struct timespec *` (`system.h:319-339`). The reference checkout does not include the toolchain's `time.h` definition, so this review cannot confirm the target C struct's field width or layout. Verify against the exact devkitPPC newlib headers before treating this as an ABI mismatch.
- The C `SYS_AllocateFramebuffer` directly returns `memalign(32, VIDEO_GetFrameBufferSize(rmode))` (`system.c:1347-1350`). Rust has an additional aligned static framebuffer pool fallback in `ogc-system/src/lib.rs` (`allocate_framebuffer` and `framebuffer_pool_alloc`) when the low-arena allocation fails. This changes allocation-failure behavior, but appears to be a deliberate Rust resilience addition, not an accidental parity claim.

## Intentional Rust additions

- Host snapshots, probe state, injectable startup/reset operations, and host implementations support verification without hardware. They are not part of the C public API.
- The high-level `ogc-system` crate adds safe wrappers and SRAM field helpers around the low-level interface. These do not alter the C struct layouts.
- Rust rejects invalid arena alignment/size and out-of-range wireless-ID channels. C assumes valid input (the wireless accessor indexes the four-element array directly); the Rust checks are defensive additions.

## 2026-10-04 implementation handoff

Implementer: `/root`. Independent static re-review is needed; the review thread handles it. The SRAM MSR lock path now saves both external-interrupt and floating-point enable state and restores those saved bits through `ogc_sys` helpers. `SYS_Init` records the first initialization stage where floating point is disabled, and `ogc-system` exposes that diagnostic to the LWP probe. This adds observability for the LWP context contract; it does not change initialization ordering or claim a C API match for the diagnostic.

The target library build and `cargo xtask build-dols` passed. The PowerPC `ogc-system-sys` test target does not compile because its existing tests have target cfg, callback ABI, and unsafe-call errors; those tests were not run. No hardware verification was performed.


## Independent re-review — initialization diagnostics and SRAM MSR restore

Reviewer: `worker_c`. Implementer: `/root` (commit `fd886ce`, with preceding shared changes recorded in `2c26784`). I inspected the complete `ogc-system` and `ogc-system-sys` diff and compared SRAM access with C `__SYS_LockSram`/`__SYS_UnlockSram` call paths and `SYS_Init` ordering in `../../C-sources/libogc/libogc/system.c:967-997,1508-1732`. The diagnostic records the first observed stage with MSR.FP clear and does not change startup operation order. The SRAM critical section now saves and restores both MSR.EE and MSR.FP while preserving unrelated current MSR bits. I found no confirmed mismatch in this handoff. The broader static-review scope and earlier uncertain ABI/allocation differences remain open as recorded above. I ran no checks for this static re-review; implementation validation is recorded in the handoff. No hardware verification was performed.


## 2026-10-05 Rust-owned Arena2 setter

Implementer: `/root`. `ogc-system-sys::sys_set_arena2_lo` no longer imports or calls the C `SYS_SetArena2Lo` symbol. On Wii it disables interrupts, updates the Rust-owned MEM2 low-boundary state, and restores interrupts, matching the reference setter's observable operation without linking C. Independent target compilation and re-review are still required.

## Independent re-review — Rust-owned Arena 2 setter (2026-10-05)

Reviewer: `worker_e`. On the Wii profile, `sys_set_arena2_lo` masks interrupts, stores the new address in `SYS_ARENA2_LO`, and restores the prior interrupt state (`crates/core/ogc-system-sys/src/lib.rs:3786-3800`). The Rust getter, size calculation, and low-arena allocator all use that same state (`:3778-3780,3829-3859`). This matches the bounded state-update and interrupt-preservation behavior of C `SYS_SetArena2Lo` (`../../C-sources/libogc/libogc/system.c:1252-1259`) within the Rust-owned runtime. It intentionally does not call or define C's private `__sysarena2lo` state; C `_sbrk_r` continues to use the C setter/getter pair (`sbrk.c:27-68`), so mixed Rust/C allocator coordination is not established by this port.

One target-availability mismatch remains in the surrounding Arena 2 API. C declares the Arena 2 low/high getters and setters and size function only inside `#if defined(HW_RVL)` (`../../C-sources/libogc/gc/ogc/system.h:410-419`). Rust exposes `sys_get_arena2_lo`, `sys_set_arena2_lo`, `sys_get_arena2_hi`, `sys_set_arena2_hi`, `sys_get_arena2_size`, and `sys_alloc_arena2_mem_lo` without a GameCube cfg (`crates/core/ogc-system-sys/src/lib.rs:3778-3859`); the GameCube branch can update the Rust atomic. This makes those Rust APIs available where the C API is absent. Keep this target-surface difference open unless the extra GameCube API is documented as an intentional Rust-only addition.

Result: the bounded Rust-owned setter update passes static comparison for its internal state and IRQ ordering. The crate remains open for the target-availability mismatch and for the mixed C/newlib boundary question. `cargo check -p ogc-system-sys --target powerpc-unknown-linux-gnu --lib` passed. This check does not prove final application symbol resolution or mixed-runtime behavior. No tests were run and no hardware verification was performed.

## 2026-10-05 Arena2 API and ABI fix handoff

Implementer: `notOrrytrout`, commit `fe1735c`. Arena2 APIs are now Wii-only, matching C's `HW_RVL` surface. `ogc-system-sys` owns the public `SYS_GetArena2Lo`, `SYS_SetArena2Lo`, `SYS_GetArena2Hi`, `SYS_SetArena2Hi`, `SYS_GetArena2Size`, and `SYS_AllocArena2MemLo` C ABI symbols instead of importing them from libogc. The exported ABI functions and Rust wrappers share the same Arena2 low/high state and guard boundary access with the existing IRQ save/restore path.

This resolves the prior mixed-boundary concern under the project rule that the C tree is reference-only. A linked newlib allocator that calls the public `SYS_*Arena2*` functions resolves those calls to the Rust definitions, so it shares the Rust boundary without an unresolved libogc C symbol. The private C `__sysarena2lo` variable is not part of the runtime and is not required. `SYS_AllocArena2MemLo` advances the same low boundary through the Rust-owned setter.

Independent re-review should verify Wii/GameCube API availability, exported symbol ownership at final link, IRQ preservation, and Arena2 allocation arithmetic. No hardware validation is claimed by this handoff.

## 2026-10-05 completion review

`ogc-system` is now `reviewed`. The inspected startup, reset, Arena, SRAM, alarm, and allocation paths have no confirmed non-safety mismatch. Arena2 publication is supplied by the Rust-owned `ogc-system-sys` ABI boundary, so no unresolved libogc C symbol is part of this result. Defensive pointer/allocation checks remain safety behavior. `ogc-system-sys` has a separate `needs_re_review` row for its recent Arena2 ABI change.

## 2026-10-07 font encoding report fix

The Dolphin `general_probe` artifact reported font encoding `0xFFFFFFFF`, outside the C API's only valid values, 0 and 1. `SYS_GetFontEncoding` in C returns a cached value only when it is at most 1; otherwise it recalculates using `VIDEO_GetCurrentTvMode() == VI_NTSC` and `_viReg[55] & 0x0002` (`../../../../C-sources/libogc/libogc/system.c:1352-1365`). Rust now uses the same VI status bit rather than the component-cable bit, rejects invalid cached values, and falls back to the calculated value if an invalid concurrent cache value is observed. A regression test covers valid and invalid cached values. `cargo run -p xtask -- build-dolphin-probes` compiled the updated production probe. Target unit tests did not run: the custom `no_std` PowerPC target has no `test` crate, and the Dolphin validation attempt stopped in IOS pre-main before emitting a probe page. A passing runtime probe is still required.

## Wii System Menu return remains open — 2026-10-15

AESND run `1792110541-513590000` sent a final report, returned from report-network
cleanup and watchdog cleanup, and displayed `INFO exit entering System Menu
reset`. The user reported advancing VI frames and no menu return or reset
callback marker. DSP shutdown runs before those callbacks. The current DOL
adds DSP wait markers through the existing reset debug hook. The actual menu
return is unverified and must not be inferred from a request log or a complete
probe report. No reset sequence or persistent launch data was changed by this
diagnostic addition.

The user's C Priiloader setting is `Return To: Autoboot`, with autoboot set to
HBC. Priiloader handles `TYPE_RETURN` by applying this setting, so a successful
libogc System Menu launch can return to HBC on this console. New reset trace
events record the return-title launch result and IOS subsystem shutdown result
when these operations return. A successful title launch transfers control, so
it will not emit a result event. AESND run `1792111385-301512000` still showed
the final probe page after it logged the System Menu return request. It had 7
failed checks (2 DSP sample checks, 4 stream sample checks, and page screenshot
delivery) and does not prove whether the return-title launch or later IOS
cleanup failed.

The next run, `1792111703-453368000`, stopped in DSP shutdown stage 2. The
screen showed `INFO reset stage=7 priority=2 result=2052`; priority 2 is the
mailbox wait, and 2052 (`0x0804`) is the control-register value. The C and Rust
shutdown sequences use the same mailbox busy wait. A new diagnostic event
records the mailbox register value before that wait. The exact mailbox value
and System Menu handoff result remain unknown because the report connection
reset before the final report arrived.

Run `1792112482-437835000` uploaded build
`e832fe3d18f99b0a524312b5568e005fe9866840efc852ef297ac5c0a128ae3b`. The host
accepted no report. The user's screen photo shows page 11 with 46 passes, 8
failures, and `FAIL final report sent to host`. This confirms the probe reached
its final summary, but it does not provide the DSP mailbox value. The summary
path returned before the requested System Menu reset when report delivery
failed. The probe now records that error, keeps the recovery watchdog armed,
and continues to the requested exit path. The reset result remains unverified
until a new hardware run returns its report or screen diagnostics. The revised
DOL `b0ffd2fecec448cdb566cd893da7376631ee20c6a29ac87f9726c8bf66547239`
built with `cargo xtask build-agent-probes`. Two standalone tests of the shared
report-failure exit decision passed. The focused Dolphin run started IOS
pre-main but produced no probe output before it stopped; it is inconclusive and
does not validate this agent-report exit path.

Run `1792113309-473420000` returned a complete report, but the upload endpoint
did not return after the requested System Menu reset. The user photo shows
stage 2's mailbox value `32881` (`0x8071`); bit `0x8000` is still set. The frame
counter and step marker advanced, so the CPU was polling rather than frozen.
The reset path is waiting for the DSP mailbox busy bit to clear. The probe had
also canceled its recovery watchdog before entering this wait. The probe now
keeps that watchdog armed during a requested system reset. Hardware validation
of the watchdog return remains open.

# Agent-report watchdog execution context — 2026-11-27

The recovery alarm callback ran from the decrementer interrupt path, but it
called `reset_system` there. The periodic watchdog callback could also call
the HBC loader from interrupt context. Both paths now set an atomic action only.
A highest-priority LWP worker checks the heartbeat and runs the loader or reset
from thread context. The worker uses a static 8 KiB stack. The heartbeat check
runs every 10 ms while the worker is idle. Failure to create the worker leaves
the watchdog unarmed.

The agent system probe built for the Wii target. Strict `cargo xtask clippy`,
`cargo xtask test-host`, formatting, and inventory checks passed. The Dolphin
attempt did not verify worker scheduling, timeout, or return behavior because
the selected runner expected a different DOL and report transport; see
[`agent-recovery-runner-mismatch`](../dolphin-runs/2026-11-27-agent-recovery-runner-mismatch/README.md).
The physical Wii recovery path is not qualified. Do not use it for a physical
diagnostic until the required recovery procedure passes.

# `SYS_SetTimeslice` API follow-up — 2026-11-26

C exports `SYS_SetTimeslice(u32)` in `libogc/system.c`; Rust previously had no equivalent. The raw Rust API is `ogc_system_sys::sys_set_timeslice`, and the safe facade is `ogc_system::set_timeslice`. Both delegate to the LWP driver's dedicated timeslice deadline, which implements C's zero-disable, one-retain-or-default, and explicit-tick behavior. See the detailed scheduler comparison and Dolphin evidence in [`liblwp.md`](liblwp.md#sys_settimeslice-and-automatic-lwp-timeslicing--2026-11-26).

The raw and safe setters now have direct probe calls. Dolphin 2609a run `docs/dolphin-runs/2026-11-26-timeslice-api-inventory` passed 77 checks with 0 failures, including the C-configured interval and equal-priority thread rotation. Physical Wii verification and independent parity re-review remain pending.

# Default CPU exception diagnostics — 2026-12-17

**Open: automatic exception delivery and recovery.** Pinned C
`635e9e02` installs a default handler in `libogc/system.c:1062–1079`.
The handler displays saved CPU state and offers reload
(`libogc/default_panic.c:112–185`). Rust exposes opt-in general exception
hooks. Ordinary startup does not install an equivalent default.

The Rust `ogc_system::exception_diagnostics::ExceptionSnapshot` formatter
adds a cause label, the saved program counter and link register first, and
manual recovery guidance. Intentional improvements: formatting needs no heap
allocation and reads only the supplied values. It does not walk a stack,
dereference a saved address, force a display change, or start a timed reload.
Caller ownership of the output sink is explicit.

The focused Dolphin DOL used only synthetic saved values and ordinary output.
It did not deliver a CPU exception, exercise a display-safe exception sink,
install a vector, or perform recovery. The SDK does not yet have production
default exception rendering.

Before automatic installation, give terminal exception entry independent
scratch and a dedicated stack. Guard nested faults before modifying a prior
frame. Keep interrupts disabled in terminal dispatch. Preserve and restore
only the vectors the runtime owns; keep caller and debugger overrides.
Qualify a bounded exception-safe sink and a recovery path without invoking
ordinary blocking display or reset services in exception context.

## Developer-loader qualification — 2026-12-17

**Complete for the disposable Wii-mode Dolphin developer loader only.**
The loader runs a separately linked built-in diagnostic child. The child
accepts a versioned grant for the known Program exception slot. One
controlled software trap records the expected PC, LR and original stack
pointer. The handler uses a separate aligned stack and does not enable
interrupts. The renderer paints the dedicated framebuffer that the loader
prepared before the trap. The diagnostic child then returns to the loader;
this controlled continuation does not define general crash recovery.

The accepted grant passed all 11 checks, including both emulated VI field
address registers and framebuffer readback. The original Program vector
and both adjacent slots matched on loader return. A missing grant ran the
ordinary child without a trap. A separately controlled foreign owner was
also left untouched; the ordinary child still ran. The reproducible
sources, DOLs, receipts, and framebuffer readback are retained in the
workspace evidence archive `sdk-developer-exception-loader-20261217`.
The accepted DOL SHA-256 is
`7dd08ae6fa4527e1c09452916fe9f0c994677f7328e32e2bf0def9f89bd5ae32`.
Do not run these DOLs on physical hardware.

This is a developer-only verification result, not a default SDK or retail
feature. The developer fixture is not compiled into ordinary builds.
Stock Homebrew Channel and HBC Reborn were not modified. Current startup
does not enable diagnostics without this cooperating developer loader.
The host ownership model tested debugger precedence; no live debugger,
general exception delivery, arbitrary app launch, or hardware recovery
was tested. Full libogc default exception screen parity remains open,
outside the selected developer-loader scope.

## 2026-12-17: Nominal clock resolution

The typed Rust API now reports a nominal timebase tick for realtime and
monotonic without initializing or reading the clock. Pinned libogc
`635e9e02878dbdc11a5077089e973df33a93fea5`,
`libogc/timesupp.c:110–121` and `gc/tuxedo/ppc/clock.h:11–16,95–98`,
uses integer truncation: 16 ns on Wii and 24 ns on GameCube. The extracted
C reference returned both values. The Wii-mode Dolphin DOL returned 16 ns
for both kinds. The unchanged probe source did not compile against the
baseline because the Rust API was absent. The registered runtime probe
also includes this case. This is not an accuracy or RTC availability claim,
a physical result, or a C/Newlib export or null/errno contract.

## 2026-12-17 non-yielding microsecond delay

The public Rust `busy_wait_us` covers C `udelay` from
`gc/ogc/lwp_watchdog.h` and its timebase loop in `tuxedo/tick.c:135`.
It floors fractional ticks using the nominal target rates (60.75 MHz
Wii, 40.5 MHz GameCube). It reads the wrapping timebase without yielding,
masking interrupts, or writing a clock. Rust returns immediately for zero.
This typed API is not a raw clock-setting or Newlib ABI change.

Seven host clock tests passed. Independently reviewed Wii and GameCube
Dolphin builds observed 121,502 and 81,002 ticks for the 2 ms call, against
C floors of 121,500 and 81,000 ticks respectively. The final builds
reproduced the tested DOLs byte for byte on the current integration base.
No physical test ran. The broad source audit retained nine pre-existing
findings outside this diff, with byte-identical output against baseline.

## 2026-12-17 reset callback queue capacity

Pinned libogc `635e9e02` traverses the entire reset callback queue in
ascending priority order, FIFO for equal priorities, and always checks
SRAM once after callback processing (`libogc/system.c:354–373,1267–1289`).
Rust's prior 64-entry snapshot missed remaining callbacks and returned
not ready even if every registered callback would have succeeded.

Rust now advances a protected cursor through the existing intrusive
queue without allocating. Callbacks and diagnostic hooks execute outside
the queue lock. Unregistering a pending node advances the cursor before
the node can be released, while an already-selected callback retains its
documented in-flight lifetime. New registrations are deferred to the
next pass and merged stably. Nested diagnostic passes return not ready
without dispatching; they do not authorize reentrant system reset.
Normal startup clears an idle queue but cannot invalidate an active
diagnostic cursor.

The identical inert diagnostic DOL went from 3/5 to 5/5 in both Wii
and GameCube modes in private headless Dolphin. It dispatched 65 ready
callbacks and all 66 with a final-position rejection, and preserved
enabled and disabled external-interrupt states through registration,
dispatch, and removal. These DOLs ran a non-final diagnostic pass with
WPAD disabled, not a real reset. The extracted C traversal passed six
inert cases, and the extracted Rust host fixture separately exercised
the final flag, SRAM failure, deferred insertion ordering, cursor repair,
and reentry. Actual shutdown, physical interrupt timing and controller
shutdown were not tested.

## 2026-12-19: Development watchdog caller-stub recovery

The [development wrapper probe](../../probes/ogc-system-probe/src/dev_wrapper_probe/main.rs)
compiled and linked from WRS base `27357ec59c0d8266952d1a60d65c4980c4a6f55f`
plus the working diff with SHA-256
`bfe2978f0526e173712959fff40c2982358182e018849f856dbb5103d6a1bd8a`.
The development DOL SHA-256 was
`069e3eae4d5d1c1dd30877695c423f047998eaf58425c957295c484d4ad77b67`.
The shared test runner used Dolphin NoGUI 2609b, headless Metal,
debug mode, and separate private NAND profiles. It used no SD or USB
passthrough and verified DOL identity against the linked ELF.

Both cases armed the wrapper deadline before application main:

- `finish-wait`: Held the normal finish path. The 10 s independent
  deadline called loader exit with status -124 and restored the caller stub.
- `report-stall`: The loopback receiver rejected an incomplete 375-byte
  payload. The guest published -110. The 30 s independent deadline
  called loader exit with status -124 and restored the caller stub.

These checks did not verify execution of the restored stub, a full HBC
return, live USB or IOS shutdown, or physical Wii recovery.

## 2026-12-19: Normal Wii exit-path controls in Dolphin

The [normal return probe](../../probes/ogc-system-probe/src/hbc_return_probe/main.rs)
was built with `--no-dev` at WRS base
`27357ec59c0d8266952d1a60d65c4980c4a6f55f` plus working-diff SHA-256
`2a2e4c8bce8e1433cad33026eed8a629795c080ed26230cca04fb9f2ab802363`.
DOL SHA-256:
`4d32d8ef6cb260e35531dce1795001e2acc4e3584bf96a6af7aa5c6568662e9f`.
ELF SHA-256:
`e169b7e0f15ecc907ccfec2b6f892311ada9ae766359bc34936b3b0c6ac9484f`.

The HBC NoGUI qualification runner at
`79223e6dc9f9de996d68ba7981c7cd737e11db23` ran the exact artifact twice in
Dolphin NoGUI 2609b-dirty with headless Metal and separate private profiles.
Both runs observed the expected entry bytes, reached `main` and
`sys_exit_to_loader` with status 0, and logged the ordered entry, system
initialization, and return request. Both processes shut down cleanly.
These standalone controls did not boot from an installed HBC and do not
establish a UI return, watchdog recovery, or physical Wii behavior.

### Installed-title recovery remains open

A separate NoGUI Metal run used the same WRS source snapshot and the
[development wrapper](../../probes/ogc-system-probe/src/dev_wrapper_probe/main.rs)
DOL SHA-256
`edc3e49776f04281e2737063ebe4281b48219b2b96ab90771f7cee8d1bea322d`.
After its 30 s deadline, status -124 reached the restored caller stub.
The debugger observed its real and virtual entry points, the stub main,
and verified entry bytes for the installed OHBC title. The guest logged
first scanout and Wiiload Listening. The independent host probe could
not connect on loopback. This HBC build binds the assigned non-loopback
IPv4 address; the isolated Mac test did not have a matching route.
Full upload readiness and a post-readiness HBC screen remain unverified.
