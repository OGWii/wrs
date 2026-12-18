# Tuxedo system compatibility review

Reviewer: `/root/reviewer_5`  
Implementer: none (first-pass review)  
Crate: `tuxedo-sys`  
C implementation: `../../C-sources/libogc/gc/tuxedo` and `../../C-sources/libogc/tuxedo`.

## Confirmed findings

1. **`KThread` is not C ABI-compatible.** C places `PPCContext ctx` first in `KThread`, followed by `next`, the state/suspend/priority fields, queue and wait/finish data, and `struct _reent r` (`../../C-sources/libogc/gc/tuxedo/thread.h:34-61`). The context is 0x2c0 bytes (`../../C-sources/libogc/gc/tuxedo/ppc/context.h:23-36`). Rust's public `KThread` contains only `state`, `suspend`, `prio`, `baseprio`, `token`, and `rc`, so its state starts at offset 0 (`crates/compatibility/tuxedo-sys/src/lib.rs:55-64`). Passing a C-allocated `KThread` to Rust therefore makes Rust write state over C's `ctx.pc`; the Rust type also cannot expose or preserve the remaining C fields. This prevents callers from treating the Rust `KThread` as the C structure.

2. **Queue wake and resume paths mark suspended or still-blocked threads running.** C's unblock path removes the thread from the queue but sets `KTHR_STATE_RUNNING` only when `!cur->suspend` (`../../C-sources/libogc/tuxedo/thread.c:253-285`). C resume decrements the suspend counter and returns without changing state when the thread remains suspended or still has a wait queue (`thread.c:99-120`). Rust unconditionally sets state to running after queue selection (`crates/compatibility/tuxedo-sys/src/lib.rs:511-520`) and after resume reaches suspend count zero (`lib.rs:364-376`), even when `THREAD_MAPS[index].wait_queue` is still non-null. The public state can therefore report a runnable thread while the LWP still keeps it blocked or suspended.

3. **Priority values above 127 are clamped instead of masked as in C.** C applies `prio & KTHR_MIN_PRIO` in both prepare and set-priority paths (`../../C-sources/libogc/tuxedo/thread.c:54-69,152-159`). Rust uses `min(KTHR_MIN_PRIO)` (`crates/compatibility/tuxedo-sys/src/lib.rs:320-324,399-409`). For example, input `0x80` becomes priority 0 in C and 127 in Rust; these values have opposite priority effects under C's convention where a smaller number is higher priority.

4. **Equal-priority queue wake order differs.** C inserts a waiter after existing equal-priority waiters and unblocks from the queue head (`../../C-sources/libogc/tuxedo/thread_priv.h:65-92`; `../../C-sources/libogc/tuxedo/thread.c:253-285`). Rust chooses the last matching map slot on an equal-priority tie because the comparison uses `<=` while scanning slots upward (`crates/compatibility/tuxedo-sys/src/lib.rs:481-510`). Map-slot order reflects allocation/reuse order, not queue insertion order, so a queue with equal-priority waiters can wake a different thread first.

5. **Zero-tick condition waits release and reacquire the mutex in Rust, while C returns immediately.** C returns `false` at the start of `KCondVarWaitTimeoutTicks` when `timeout_ticks == 0`, before modifying the mutex (`../../C-sources/libogc/tuxedo/sync.c:194-200`). Rust passes `Some(0)` to `lwp::cond_wait` (`crates/compatibility/tuxedo-sys/src/lib.rs:681-686`); the LWP path releases the mutex before setting the deadline and blocking (`crates/core/ogc-lwp-driver/src/runtime.rs:1512-1533`). This gives callers different mutex ownership and scheduling behavior for a zero timeout.

6. **Tick callbacks observe stale target values, and stop leaves the callback set.** C advances a periodic task's `target` before calling its callback, and clears `fn` before calling a one-shot task (`../../C-sources/libogc/tuxedo/tick.c:74-89`). Rust's timer engine advances its private deadline before invoking the adapter (`crates/core/ogc-lwp-driver/src/runtime.rs:751-768`), but the public `KTickTask.target` is advanced only after the callback returns (`crates/compatibility/tuxedo-sys/src/lib.rs:689-700`). A callback reading its task therefore sees the previous target in Rust. Rust's stop path clears `target` and `period` but leaves `fn_` set (`lib.rs:734-743`); C clears `fn` (`tick.c:115-132`). The public task state differs after callback and cancellation.

7. **The wrapper has fixed mapping limits absent from caller-owned C objects.** Rust stops preparing threads when its 32 `THREAD_MAPS` slots are full and stops mapping mutexes/condition variables after 64 `ObjectMap` entries (`crates/compatibility/tuxedo-sys/src/lib.rs:101-148,182-212,287-312`). These failures return silently or make lock/wait calls fail. C keeps `KThread` objects in a linked list and uses the caller's mutex/condition-variable memory directly (`../../C-sources/libogc/tuxedo/thread_priv.h:34-44,65-92`; `../../C-sources/libogc/tuxedo/sync.c:81-132,158-180`); it has no corresponding 32-thread or 64-object wrapper table limit.

8. **Mutex priority inheritance does not match C's transitive boost.** C inserts a blocked thread into the owner's waiter list, recalculates dynamic priority, and propagates that recalculation through the owner chain when necessary (`../../C-sources/libogc/tuxedo/sync.c:8-50,110-124`). Rust maps each `KMutex` to `lwp::mutex_lock` (`crates/compatibility/tuxedo-sys/src/lib.rs:215-225,596-611`); the LWP path boosts only the immediate owner (`crates/core/ogc-lwp-driver/src/runtime.rs:1401-1437`) and its recomputation scans only mutexes owned directly by one thread (`runtime.rs:813-829`). In a chain of threads blocked on owned mutexes, a high-priority waiter does not raise the ultimate owner to the same priority as C.

## Fix handoff

- **Priority normalization is fixed and needs independent re-review.** C masks the `u16` input with `KTHR_MIN_PRIO` in `KThreadPrepare` and `KThreadSetPrio` (`../../C-sources/libogc/tuxedo/thread.c:54-69,152-159`). Rust now uses the same seven-bit mask in both paths through `normalize_priority`; regression assertions cover `0x80`, `0xFF`, values above `0xFF`, and `u16::MAX` (`crates/compatibility/tuxedo-sys/src/lib.rs:299-302,366,449-455,818-826`). Implementer: `/root/worker_a`. Implementation commit: `8e45a0a`. Original reviewer: `/root/reviewer_5`. PowerPC target `cargo check` passed. The test build could not compile because this target does not provide Rust's `test` crate; tests were not run. No hardware verification was performed. An independent reviewer must compare the fix with C and inspect the full diff.

## Matching declarations and scoped differences

The checked public declarations `KThrQueue`, `KMutex`, `KRMutex`, `KCondVar`, `KTickTask`, and `PpcContext` preserve their C field order and corresponding 32-bit PowerPC field types (`../../C-sources/libogc/gc/tuxedo/thread.h:19-22`; `sync.h:9-20`; `tick.h:9-17`; `ppc/context.h:23-36`; Rust `lib.rs:29-99`). The Rust callback aliases use `extern "C"`, matching the C callback calling convention; this was introduced by commit `8864287`.

The Rust API also adds `k_thread_context_snapshot`, which returns a copy of the LWP snapshot (`crates/compatibility/tuxedo-sys/src/lib.rs:329-360`); there is no corresponding C API in the inspected Tuxedo headers. This is an additive Rust diagnostic, not a parity claim. The crate does not implement every inline/header facility from C, including `KThreadGetSelf`, `KThreadSleepUs/Ms`, `KMutexIsLockedByCurrentThread`, and the recursive-lock inline helpers. This review records those API-surface omissions but does not infer their intended use from the crate role.

## Independent re-review of current scheduler behavior

Result: **NEEDS_CHANGES**. Reviewer: `/root/reviewer_d`. Implementer for the relevant changes: `notOrrytrout`, including `8864287` (callback ABI), `c7914a1` (PowerPC context type), `01a9865` (prepared-thread state), `18eb6db` (context snapshot), and `e10a965` (LWP zero-timeout behavior). I inspected these diffs and current Rust/C sources. The zero-timeout finding below is fixed; the other confirmed scheduler mismatches remain.

### Fixed since the earlier review

- **Callback calling convention now matches C.** C declares `KThreadFn` and `KTickTaskFn` as C function pointers (`../../C-sources/libogc/gc/tuxedo/thread.h:32`; `gc/tuxedo/tick.h:9-17`). Rust aliases now use `unsafe extern "C" fn` (`crates/compatibility/tuxedo-sys/src/lib.rs:26-27`), introduced by `8864287`.
- **The PowerPC context type now matches C layout, but `KThread` still does not.** C's `PpcContext` is the first field of `KThread` (`gc/tuxedo/thread.h:34-36`) and is 0x2c0 bytes (`gc/tuxedo/ppc/context.h:23-36`). Rust now declares a `PpcContext` with matching offsets and size assertions (`lib.rs:29-53`, from `c7914a1`), but Rust `KThread` still contains only the state fields and result (`lib.rs:55-64`); it does not embed `PpcContext`, `next`, `waiters`, the wait/finish union, or `_reent r`. The `KThread` ABI mismatch and incorrect offsets therefore remain.
- **Prepared-thread initial state now matches.** C `KThreadPrepare` sets `state = KTHR_STATE_WAITING`, `suspend = 1`, masks the priority, and initializes base priority (`../../C-sources/libogc/tuxedo/thread.c:54-69`). Rust now sets the same WAITING state and suspend count (`crates/compatibility/tuxedo-sys/src/lib.rs:320-325`), fixing the earlier UNINIT state difference in `01a9865`. The priority masking mismatch remains as described below.
- **Zero-tick condition waits no longer release/reacquire the mutex.** C returns `false` before changing mutex state when `timeout_ticks == 0` (`../../C-sources/libogc/tuxedo/sync.c:194-200`). Rust still calls `lwp::cond_wait(..., Some(0))` (`crates/compatibility/tuxedo-sys/src/lib.rs:656-686`), but the current LWP implementation checks zero before `release_mutex_locked` and returns timed out (`crates/core/ogc-lwp-driver/src/runtime.rs:1514-1531`; added by `e10a965`). The prior mutex ownership/scheduling finding is fixed at the current source. This check compiles but has no Tuxedo-specific regression test asserting mutex ownership for zero timeout.

### Findings still present

- **Queue unblock and resume can mark a blocked or suspended thread RUNNING.** C queue unblock sets RUNNING only for an unsuspended thread (`../../C-sources/libogc/tuxedo/thread.c:253-285`), and C resume leaves state unchanged if suspension remains or `wait.queue` is set (`thread.c:99-120`). Rust `unblock_queue` unconditionally writes RUNNING before waking (`crates/compatibility/tuxedo-sys/src/lib.rs:481-524`), while `k_thread_resume` writes RUNNING once its wrapper suspend count reaches zero without checking `THREAD_MAPS[index].wait_queue` (`lib.rs:364-378`).
- **Priority values are clamped instead of masked.** C uses `prio & KTHR_MIN_PRIO` in prepare and set-priority (`../../C-sources/libogc/tuxedo/thread.c:54-69,152-159`). Rust uses `min(KTHR_MIN_PRIO)` in both paths (`crates/compatibility/tuxedo-sys/src/lib.rs:287-327,399-410`). For input `0x80`, C stores 0 while Rust stores 127.
- **Equal-priority waiter order differs.** C inserts after existing equal-priority threads (`../../C-sources/libogc/tuxedo/thread_priv.h:65-92`) and removes from the queue head (`thread.c:253-285`). Rust scans fixed mapping slots and replaces an equal-priority selection on `<=` (`crates/compatibility/tuxedo-sys/src/lib.rs:481-510`); the last matching slot can be selected regardless of actual queue insertion order.
- **Tick callback-visible task state still differs.** C advances a periodic task's `target` before calling the callback and clears a one-shot task's `fn` before its callback (`../../C-sources/libogc/tuxedo/tick.c:74-89`), and stop clears `fn` (`tick.c:115-132`). Rust calls the callback before advancing public `KTickTask.target` and does not clear `fn_` on stop (`crates/compatibility/tuxedo-sys/src/lib.rs:689-700,734-743`).
- **Rust has fixed thread and sync-object mapping capacities.** The adapter returns early when its 32 `THREAD_MAPS` slots or 64 mutex/condition mapping slots are exhausted (`crates/compatibility/tuxedo-sys/src/lib.rs:101-102,182-212,287-312`). C keeps threads in its linked list and uses caller-owned sync objects directly (`../../C-sources/libogc/tuxedo/thread_priv.h:34-44,65-92`; `sync.c:81-132,158-180`), without these wrapper mapping limits.
- **Priority inheritance still stops at the immediate mutex owner.** C `KThreadUpdateDynamicPrio` reorders the blocked thread in its wait queue and walks from a mutex waiter to that mutex's owner (`../../C-sources/libogc/tuxedo/sync.c:8-50`), called when adding a waiter (`sync.c:110-124`). Rust `mutex_lock` raises only the current mutex owner (`crates/core/ogc-lwp-driver/src/runtime.rs:1437-1444`). `recompute_priority_locked` scans mutexes owned by that one thread but does not continue along the thread's own wait chain (`runtime.rs:826-842`). A high-priority waiter therefore does not boost the ultimate owner through a multi-mutex chain as C does.

### Validation

`cargo check -p tuxedo-sys --tests --target powerpc-unknown-linux-gnu` passed; this compiled the PowerPC test code, but tests did not run. No hardware verification was performed. Callback ABI and prepared-state fixes were source-checked against the C declarations and functions. The zero-timeout path was checked in C, the Tuxedo adapter, and the current LWP runtime. Remaining mismatches keep the crate open.

## Validation and review scope

Static source comparison only. No builds or tests were run. No hardware verification was performed. Relevant Rust implementation history inspected: `c7914a1` (PowerPC context type), `8864287` (C callback ABI), `01a9865` (prepared-thread state), `2073b25` (scheduler operation validation), and `18eb6db` (context snapshot addition).

## Independent timer sub-audit

Reviewer `/root/reviewer_4` compared the `KTickTask` adapter and Rust timer engine with C `tuxedo/tick.c` and `lwpc_alarm.c`. The additional evidence is in [`liblwp-tick-audit.md`](liblwp-tick-audit.md). It confirms equal-deadline callback order and fixed timer capacity differences, plus public `KTickTask` target/function/link state differences. The underlying timer engine's periodic catch-up and callback context match C for ordinary intervals; exact half-range wrap ordering also differs.

## Implementer handoff: equal-priority waiter FIFO

Implementer: `/root/worker_b`. Commit: `a99dd96` (`Preserve FIFO for equal priority waiters`). The thread map now records a fresh enqueue sequence whenever a thread enters a queue. Unblock selection compares priority first and enqueue sequence second, and refreshed queue bounds use the same FIFO tie order. Reused map slots therefore do not change the order of equal-priority waiters. Regression coverage verifies the older equal-priority waiter wins even when its map slot is higher, and checks sequence comparison across counter wrap.

Validation: `cargo check -p tuxedo-sys --tests --target powerpc-unknown-linux-gnu` passed; tests compiled but were not run. `git diff --check` passed. `cargo fmt -p tuxedo-sys -- --check` reports the pre-existing top-level compile-error formatting difference; changed code follows rustfmt output. No hardware verification was performed.

This handoff covers only FIFO order for equal-priority queue waiters. Independent static re-review is needed. `KThread` ABI, priority masking, tick task state, queue/resume state handling, mapping capacity, and priority inheritance findings remain open.

## Independent re-review: equal-priority waiter FIFO

Result: **NEEDS_CHANGES** for full C parity. Reviewer: `/root/reviewer_b`. Implementer: `/root/worker_b`. Implementation commit: `a99dd96` (`Preserve FIFO for equal priority waiters`); handoff: `fba5fab`. I inspected the complete implementation diff, current Rust queue operations, the C queue insertion/unblock code, and the adjacent C priority-update path.

### FIFO behavior that passed

For waiters whose priority does not change while they wait, the fix matches C's equal-priority ordering. C's `KThrQueueGetInsertPosition` advances past existing entries whose priority is `<=` the new thread's priority, so a new equal-priority waiter is inserted after existing waiters (`../../C-sources/libogc/tuxedo/thread_priv.h:65-92`). `KThrQueueUnblockCommon` then removes matching waiters from the head in that order (`../../C-sources/libogc/tuxedo/thread.c:253-285`). Rust now assigns a fresh `wait_order` at each `k_thr_queue_block`, selects by priority and then oldest order in `unblock_queue`, and uses the same tie-break when rebuilding the exposed queue bounds (`crates/compatibility/tuxedo-sys/src/lib.rs:243-297,490-560`). Reuse of a lower map slot no longer makes a later waiter overtake an older equal-priority waiter.

### Remaining mismatch

The ticket records the original enqueue time, but C can reinsert a waiter when its priority changes. `KThreadSetPrio` calls `KThreadUpdateDynamicPrio`; when the effective priority changes, that function removes and reinserts the thread in its wait queue (`../../C-sources/libogc/tuxedo/thread.c:152-159`; `../../C-sources/libogc/tuxedo/sync.c:8-48`). That insertion order determines its position among any newly equal-priority waiters. Rust `k_thread_set_prio` updates the mapped object's priority and LWP priority but does not refresh the Tuxedo queue bounds or assign a new queue-order ticket (`crates/compatibility/tuxedo-sys/src/lib.rs:436-449`). `unblock_queue` will select by the new priority but still use the old `wait_order` for ties, so a waiter whose priority changed can wake in a different order from C. The added regression tests call only `consider_waiter` with preassigned tuples and test ticket wrap; they do not cover changing a blocked waiter's priority or compare the resulting order with C's requeue behavior (`lib.rs:803-827`).

The slot-reuse and wrap tests therefore support the ordinary FIFO correction, but do not establish parity across the priority-update path. Other Tuxedo findings recorded above remain open. This result does not mark `tuxedo-sys` complete.

### Validation


`cargo check -p tuxedo-sys --tests --target powerpc-unknown-linux-gnu` passed. This compiled the tests; they did not run. `git show --check a99dd96` passed. No hardware verification was performed.
# Independent current-source re-review of `a99dd96` (2026-10-03)

**Result: NEEDS CHANGES.** Reviewer: `/root/reviewer_d`. Implementer: worker identity not established in available handoff; commit `a99dd96`.

The enqueue-sequence fix matches C for equal-priority waiters whose priorities do not change. It does not match C when a blocked waiter changes effective priority: C `KThreadSetPrio` calls `KThreadUpdateDynamicPrio`, which removes and reinserts the waiter in its wait queue (`C-sources/libogc/tuxedo/thread.c:152-159`; `sync.c:8-50`). Rust updates priority fields but keeps its original `wait_order` (`crates/compatibility/tuxedo-sys/src/lib.rs:436-446`), so an A/B tie can wake in a different order after A changes to B's priority. The added tests cover slot reuse and counter wrap, not reprioritization (`lib.rs:803-827`).

The broader current-source audit confirms additional differences: the Rust `KThread` record does not match C's embedded context and link/wait/finish/reentrancy fields; priority normalization clamps in Rust but masks to 7 bits in C; Rust resume/unblock/cancel set RUNNING without C's suspended/blocked-state guards; suspend can replace `WAITING_MUTEX`; join behavior differs for unstarted and repeatedly joined threads; and tick callback target/function state changes occur in a different order (`tuxedo/thread.h:34-61`, `thread.c:54-69,99-149,152-183,253-327`, `tick.c:74-89,115-132`; Rust `lib.rs:55-64,357-360,401-430,436-468,519-560,595-609,725-779`). Resolved zero-timeout, initial prepared state, callback ABI, standalone `PpcContext` layout, and unchanged-priority FIFO findings are stale and should not be carried forward.

Validation: `cargo check -p tuxedo-sys --tests --target powerpc-unknown-linux-gnu` passed; tests compiled but did not run. No hardware verification was performed.


## Independent re-review — C priority mask

Reviewer: `worker_c`. Implementer: `worker_b` (commit `8e45a0a`; handoff in `48e3534`). I inspected the complete `KThreadPrepare` and `KThreadSetPrio` diff. Both now normalize the supplied priority with `KTHR_MIN_PRIO` (`0x7f`) before storing it or converting it for the LWP scheduler. C masks both values with the same constant (`../../C-sources/libogc/tuxedo/thread.c:54-67,152-162`). The regression cases cover values with high bits set and the maximum masked value. I found no mismatch in these two priority paths. The earlier priority-normalization finding is resolved by this fix and should be treated as stale in the historical audit above. Separate Tuxedo ABI, tick task, queue, and inheritance findings remain open. I ran no checks for this static re-review; implementation validation is recorded in the implementation handoff. No hardware verification was performed.

## 2026-10-05 fix handoff: tick callback state and waiter reprioritization

Implementer: `/root`. C clears a one-shot task's function before invoking it, advances a periodic task's public target by its period before invoking it, and reinserts a blocked waiter when its effective priority changes (`../../C-sources/libogc/tuxedo/tick.c:74-89,115-132`; `thread.c:152-159`; `sync.c:8-48`). Rust now prepares the public tick-task state before calling the callback, clears the callback when stopping a task, and gives a blocked waiter a new queue-order ticket when its priority changes, then refreshes exposed queue bounds. Added PowerPC test coverage for one-shot and periodic callback state, task stop, and priority requeue ordering.

Validation: `cargo check -p tuxedo-sys --tests --target powerpc-unknown-linux-gnu` passed; test code compiled but tests did not run. `cargo fmt -p tuxedo-sys -- --check` passed. Independent static re-review is needed. `KThread` ABI, LWP priority inheritance, queue-state behavior, mapping capacity, and other recorded Tuxedo findings remain open. No hardware verification was performed.

## 2026-10-05 fix handoff: suspended queue/resume public state

Implementer: `/root`. Tuxedo public thread-state transitions now keep C's suspension and wait guards. `KThreadResume` does not mark a thread running while it still has an external wait queue or while its public state is a mutex wait; repeated resume at suspend count zero is a no-op. `KThreadSuspend` changes the public state to `WAITING` only on the first suspension of a running thread, so an already-suspended or mutex-waiting thread keeps its existing state. Queue unblock and cancel clear the queue/token state but mark the thread `RUNNING` only when its suspend count is zero, matching `KThrQueueUnblockCommon` and `KThrQueueCancel`. A regression checks that external unblock preserves the public waiting state while suspended. Independent compile/static validation is required. `KThread` ABI/layout, join edge behavior, fixed mapping/storage capacity, and other recorded compatibility findings remain open.


## 2026-10-05 fix handoff: KThreadJoin completed/unstarted behavior

Implementer: `/root`. C blocks in `KThreadJoin` only when `state >= KTHR_STATE_RUNNING`; otherwise it returns the stored finish result directly. Rust now does the same. An uninitialized/unstarted `KThread` therefore returns its stored `rc` without requiring an internal thread-map entry, and repeated joins after a completed join return the same stored result instead of `-1`. A PowerPC regression checks `UNINIT`, `FINISHED`, `RUNNING`, and `WAITING` dispatch behavior. Independent compile/static validation is required. `KThread` ABI/layout and fixed mapping/storage capacity remain open.

## Independent re-review — 2026-10-05 Tuxedo state and scheduler fixes

**Result: NEEDS CHANGES for full Tuxedo parity; the bounded changes below pass source comparison.** Reviewer: `worker_e`. I reviewed commits `384529b` (blocked-waiter priority requeue), `d31aff7` (tick task links and callback-visible state), `b89b40a` (suspended queue/resume state), and `5dd9c53` (join edge behavior), with current Rust and C sources.

- **Blocked-waiter requeue and transitive priority inheritance pass in current source.** C recomputes dynamic priority and removes/reinserts a blocked thread when that priority changes, then follows its mutex owner when the waiter is blocked on a mutex (`../../C-sources/libogc/tuxedo/sync.c:8-50`). Rust assigns a new wait-order ticket only when a blocked priority waiter's effective priority changes (`crates/core/ogc-lwp-driver/src/runtime.rs:808-816`), and `recompute_priority_chain` follows blocked mutex owners until priority stays unchanged or the chain ends (`:1055-1107`). `set_thread_priority`, mutex acquisition, and mutex release call that chain update (`:1109-1122,1428-1438,1500-1535`). For external Tuxedo queues, `k_thread_set_prio` also refreshes mapped queue bounds after changing its wait-order ticket (`crates/compatibility/tuxedo-sys/src/lib.rs:466-489`). This follows C's priority requeue and owner-chain propagation. The older note above that says Rust boosts only the immediate mutex owner is stale for current source.
- **Tick task public state and links pass within the timer adapter.** C inserts by signed wrapping target order, inserts new equal-target tasks before existing ones, advances periodic targets and requeues before callback, clears one-shot `fn`, and dequeues on stop without clearing `next` (`../../C-sources/libogc/tuxedo/tick.c:8-40,74-91,94-132`). Rust uses the same sequential comparison, updates target/function and the intrusive list before callback, and leaves removed `next` and stopped target/period intact (`crates/compatibility/tuxedo-sys/src/lib.rs:768-845,857-910`). Rust also replaces an active task by pointer identity, as C does. The LWP timer engine still has a fixed 64-entry capacity while C's task list has no such cap; a full timer table can reject a task that C would enqueue (`crates/core/ogc-lwp-driver/src/runtime.rs:44,2319-2400`).
- **Suspended queue/resume state passes for the reviewed transitions.** C only marks a resumed or unblocked thread RUNNING after suspension and queue guards allow it (`../../C-sources/libogc/tuxedo/thread.c:99-120,253-285,307-327`). Rust preserves WAITING/WAITING_MUTEX while a thread remains suspended or queued, and marks it RUNNING after unblock only when its suspend count is zero (`crates/compatibility/tuxedo-sys/src/lib.rs:161-165,421-458,568-608`). This accepts the bounded public-state correction; it does not establish full scheduler-state parity.
- **Join edge behavior passes.** C returns the stored finish result directly for a state before RUNNING and blocks for RUNNING or later (`../../C-sources/libogc/tuxedo/thread.c:164-175`). Rust uses the same state boundary and returns its stored result before requiring a thread-map entry (`crates/compatibility/tuxedo-sys/src/lib.rs:492-518`). The broader `KThread` layout remains incompatible, so this is a bounded control-flow result, not an ABI acceptance.

Confirmed mismatches remain: Rust `KThread` omits C's embedded `PPCContext`, intrusive links/waiter queue, wait/finish union, and `_reent` state (`../../C-sources/libogc/gc/tuxedo/thread.h:34-61`; Rust `lib.rs:55-64`); Rust retains fixed thread/object mapping capacities where C uses intrusive caller-owned objects (`Rust lib.rs:101-212`; C `thread_priv.h:34-92`, `sync.c:81-132,158-180`). Tick registration also remains capped by the LWP timer table (`ogc-lwp-driver/src/runtime.rs:44,2319-2400`). These findings keep the crate open.

Validation: `cargo check -p tuxedo-sys --target powerpc-unknown-linux-gnu --tests` passed and compiled the test code; tests were not run. No hardware verification was performed.

## 2026-10-06 dynamic shared timer storage

The shared LWP timer engine used by `KTickTask` is now workspace-backed and has no fixed 64-entry timer table. Active timer nodes are intrusive and completed/cancelled nodes are recycled, so Tuxedo task registration is limited by the LWP workspace rather than an arbitrary timer count. No allocator operation is performed when a one-shot timer completes in decrementer context. This closes the recorded shared 64-timer capacity mismatch; Tuxedo remains blocked by `KThread` ABI/pointer semantics and fixed thread/synchronization mapping limits.

## 2026-10-06 KThread ABI, intrusive synchronization, and compatibility completion pass

The previously recorded structural Tuxedo blockers are closed at source level. `KThread` now follows the C field order and 32-bit layout: the 0x2c0 `PPCContext`, global-list link, state/suspend/priorities, waiter queue, wait/finish union, and 512-byte newlib `_reent` are all present. Compile-time offset/size assertions cover the PowerPC ABI layout.

The fixed 32-entry thread map and 64-entry mutex/condition maps were removed rather than enlarged. Threads use the public intrusive links from `KThread`; object-to-LWP lookup uses the driver's live argument registry. Mutex ownership is stored directly in `KMutex.owner`, mutex waiters use the owner's `KThread.waiters`, and condition variables use the same shared intrusive queue/key model as C. Priority inheritance follows the owner chain and queue reinsertion uses the same priority/FIFO ordering rules.

The public `KThread.ctx` is now updated at the scheduler's actual context-save points. Cooperative switches copy the just-saved 176-word context before the next context is loaded, and interrupt-return saves mirror the exception context immediately. The mirror is stored as a raw byte pointer and Rust snapshots use unaligned reads, so the implementation does not impose the driver's internal 32-byte `Context` alignment on the C-layout `KThread.ctx`. The public embedded `_reent` is registered as the running thread's authoritative newlib storage rather than remaining an initialized but disconnected copy.

The remaining inline/header facilities are also represented through shared Rust primitives: current-thread lookup, microsecond/millisecond sleep conversion, current-owner mutex query, recursive mutex lock/try/unlock, and nanosecond/microsecond/millisecond condition waits. The legacy `KrMutex` Rust spelling remains available and `KRMutex` is provided as the C-header-compatible alias.

Intentional safety differences are retained and documented: invalid mutex ownership is rejected rather than spinning forever, recursive unlock at count zero is ignored rather than underflowing, null/invalid object pointers are checked where C would dereference them, and live LWP handles are validated before mapping them back to caller-owned objects.

One confirmed non-safety blocker remains after this pass: `KThread.ctx` is a saved-state mirror, not the scheduler's authoritative restore source. C restores directly from the caller-owned `KThread.ctx`, so a caller may edit a suspended thread's saved context before resume; Rust currently restores from its private scheduler context and would ignore such edits. This is an observable ABI/state difference and keeps `tuxedo-sys` at `parity_blocked`.

All other named structural findings in this tranche are closed at source level: the embedded `_reent` is authoritative, fixed thread/mutex/condition maps are gone, queues are intrusive, the dynamic-capacity limits are removed, and the checked inline/header compatibility helpers are present.


## 2026-10-06 authoritative KThread context restore

The final named Tuxedo structural blocker is closed at source level. C restores a selected thread directly from `KThread.ctx` in both ordinary `KThreadSwitchTo` and interrupt-return context changes (`../../C-sources/libogc/tuxedo/thread.c:83-96`; `../../C-sources/libogc/tuxedo/interrupt_asm.S:48-103`). The shared Rust LWP scheduler now uses caller-owned context storage as the authoritative restore source whenever a thread has registered a context mirror. Immediately before either a cooperative restore or an interrupt-return restore, it copies the caller-owned bytes into the driver's aligned private `Context` and restores from that aligned copy. A caller edit to a suspended `KThread.ctx` therefore affects the resumed register state as it does in C.

The copy is byte-based. It does not create a Rust `Context` reference to the caller-owned object and therefore does not impose the driver's 32-byte internal alignment on the C-layout field. Save behavior remains unchanged: cooperative and interrupt saves first update the driver's private context and then mirror the saved bytes back to `KThread.ctx`. The same centralized restore helper is used by both restore paths. Because a prepared Tuxedo thread now starts directly from its public context, the Rust `k_thread_exit` target stored in LR uses the C ABI, matching C's `KThreadExit` return path.

A focused regression exercises an intentionally non-`Context`-aligned, four-byte-aligned caller buffer and verifies that edited PC, LR, GPR, and GQR fields are consumed into the aligned restore context. This is source-level regression coverage; the current sandbox has no Rust toolchain, so `cargo check`, `cargo test`, and the PowerPC probe build could not be rerun here. `git diff --check` and repository-level static inspection remain applicable. Independent runtime re-review is still required.

## 2026-11-02 exiting FPU owner cleanup

Reference commit: `7d4b8b3e` in C libogc. The Rust Tuxedo exit path now reads
SPRG3 with interrupts disabled and clears it only when it still names the
exiting `KThread`. The thread adapter routes a returned entrypoint through
`k_thread_exit`, so normal return and explicit Tuxedo exit use the same cleanup
path. The LWP Dolphin probe sets SPRG3 to the worker's Tuxedo object before the
worker exits, then checks that the register is zero after join. This tests the
cleanup transition; it does not establish Rust's FPU ownership policy, which
remains eager in the LWP context switch.

The final LWP probe passed in Dolphin 2609a: 149 checks, 0 failures. The SPRG3
check passed. Its DOL SHA-256 is
`1459c0c5eb6db32c64d1182b31526d010001dfbe187d9fcf999d73b67d373559`. See
`docs/dolphin-runs/2026-11-02-tuxedo-fpu-owner-final/suite.json` and
`lwp_probe/probe.log`. An earlier run with the same DOL hash timed out at boot
stage 0. The retry passed. Both reports are kept in
`docs/dolphin-runs/2026-11-02-tuxedo-fpu-owner-failed-artifact/` and
`docs/dolphin-runs/2026-11-02-tuxedo-fpu-owner-final/`.

## 2026-12-17: Missing native Tuxedo contracts

Source comparison: SDK `f6e11922`, pinned C `635e9e02878dbdc11a5077089e973df33a93fea5`.
`tuxedo-sys` is the declared Tuxedo compatibility crate. No exclusion for
these contracts was found. No runtime or hardware result is claimed.

- **Open implementation: caller-backed mailbox.** C
  `gc/tuxedo/mailbox.h:17–31` and `tuxedo/mailbox.c:8–67` implement
  `KMailboxPrepare`, `KMailboxTrySend`, `KMailboxTryRecv`, and
  `KMailboxRecv` as one public caller-storage family. The Rust Tuxedo
  facade (`crates/compatibility/tuxedo-sys/src/lib.rs`) has no equivalent.
  `MQ_*` offers FIFO and blocking/nonblocking operations but allocates
  private workspace storage (`crates/core/ogc-lwp-driver/src/runtime.rs:3292`).
  Next: expose the caller-storage contract and compare full/empty, FIFO
  wraparound, and blocked receiver wakeup with C.
- **Implemented: replacement-capable thread-switch callback.**
  C `KThreadSetSwitchCallback` (`gc/tuxedo/thread.h:33,92–95`) selects a
  saved context during an interrupt-return switch or `__PPCContextJump`
  (`tuxedo/interrupt_asm.S:71–81,165–167`). Rust exposes the native hook as
  `k_thread_set_switch_callback` and uses it in both scheduler paths.
  The return value is compared to live native registrations without
  dereferencing it. A null, foreign, suspended, or already joined result
  is ignored. The actual choice advances the cursor for its priority.
  Rust does not call this hook for non-native LWP destinations, and the
  cooperative path calls the hook before saving the outgoing context.
  Native object storage must remain live; raw pointer identity does not
  prevent a stale pointer from aliasing a subsequently reused address.
  The callback runs with interrupts masked and must not block, invoke
  scheduling, enable interrupts, or unwind.
  The in-tree LWP probe covers registration, replacement on both paths,
  refused targets, clearing, and reuse of joined storage. Physical Wii
  verification remains open.

### Caller-backed mailbox implementation

`tuxedo_sys::mailbox::KMailbox` borrows the caller's word storage
and uses no allocation or per-mailbox scheduler slot. Like C
`tuxedo/mailbox.c:8–67`, the try calls do not wait, and the receive
call waits for an empty ring to become nonempty. The masked ring update
and scheduler's atomic pending-count comparison prevent a missed wake.
A send makes one waiting receiver runnable by effective priority,
with FIFO ordering for equal priorities. The original Rust send
did not force a cooperative switch. The ordinary selected-waiter
handoff below supersedes that behavior. Rust rechecks the actual ring
after a wake, rejects empty/oversized backing storage
and returns an error if a blocking wait is attempted in exception
context or with interrupts disabled. The typed borrowing API does not
export C struct layout or symbols. No physical hardware result is claimed.

## 2026-12-17: GameCube duration wrappers

**Implementation corrected; independent review and hardware verification are separate.**
The pinned C `KThreadSleepUs/Ms` and `KCondVarWaitNs/Us/Ms` use the target-specific
timebase rate: 40.5 MHz on GameCube and 60.75 MHz on Wii
(`635e9e02`, `gc/tuxedo/thread.h:82–90`, `gc/tuxedo/sync.h:75–85`,
`gc/tuxedo/ppc/clock.h:5–13,72–94`). The Rust wrappers share fixed Wii
conversions (`6a17c60f`,
`crates/compatibility/tuxedo-sys/src/lib.rs:487–506,790–796,1147–1162`).
On GameCube a 100 ms sleep or timed wait requests 6,075,000 ticks
instead of 4,050,000. This is an existing API with incorrect GameCube
duration conversion, not a missing scheduler or a raw-tick discrepancy.

The GameCube build now uses the reduced 40.5 MHz ratios for the
nanosecond, microsecond and millisecond wrappers. Its raw-tick paths and
the Wii conversions are unchanged, including the pre-existing earlier
overflow boundary of the Wii millisecond intermediate versus C.

Wii and GameCube Dolphin runs were matched with the same focused source.
Clean baseline `7db590f1` failed all five GameCube elapsed-tick checks
(6,075,717–6,076,067 ticks). Clean code `d91ff2b1` passed all five
(4,050,674–4,051,175). In both, the three condition waits timed out and
reacquired the mutex. The Wii control passed before and after with an
identical DOL. The registered Wii-mode `lwp_probe` passed 300/300.
Extracted production conversion unit tests also passed under both
configurations on the host. The focused DOL source, run receipts, and
registered result are retained in the workspace verification archive
`sdk-tuxedo-duration-20261217`. No physical hardware was used.

## Native condition wait publication, 2026-12-17

Pinned C 635e9e02 disables interrupts from mutex release through condition
enqueue and, for a timed wait, through timer start and stop. Reacquisition
also precedes restoring the caller's interrupt state (tuxedo/sync.c:168–220).
The native Rust wait now follows that ordering. Priority inheritance still
updates both owners, but the condition-specific handoff defers switching
or interrupt nomination until the block is published. Ordinary native mutex
calls and the legacy LWP condition wait path are unchanged.

The focused emulator probe used the same public production calls in Wii and
GameCube modes, without injected hooks. At fe482327 the native one-tick
wait lost its timeout and returned as signaled only when a separate rescue
timer ran at 300,918 ticks. In the candidate it timed out at 1,343 ticks,
reacquired the mutex and did not use the rescue signal. In both modes
the contention case now waits until queue enrollment and mutex handoff
before the medium-priority notifier can signal. Both runs retained owner,
priority, and join checks. Zero, ordinary timeout, ordinary IRQ signal and
untimed control paths passed. The registered Wii-mode LWP probe passed
301/301. The unchanged in-tree focused source rebuilds to the same tested
DOL bytes. Independent source review approved this specific change.

See probes/tuxedo-cond-order and the workspace verification archive
sdk-native-cond-order-20261217. Physical hardware, timer-slot exhaustion,
and broader native synchronization parity remain unverified.

## 2026-12-17 direct token-queue return ordering

Pinned C libogc `635e9e02` updates all matching queue entries first, then
nominates the first unsuspended waiter. It switches before returning only
for a strictly higher-priority nominee (`tuxedo/thread.c:260–334`,
`tuxedo/thread_priv.h:120–126`). Direct Rust value/mask one/all and
cancel now preserve that ordinary-context ordering. The driver validates
that the nominated thread is still ready and strictly higher priority;
it does not use a generic yield or choose an unrelated ready thread.
Condition operations retain their separate deferred policy. Mutex and
mailbox policies did not change.

Identical focused Wii and GameCube probes improved from 6/11 to 11/11
in private headless Dolphin. They cover higher-priority unblock/cancel
before return, equal/lower non-preemption, suspended unblock/cancel,
zero/nonmatching and wrong-queue controls, FIFO nomination after all
matches are unlinked, and a higher-priority unrelated ready peer.
The real decrementer-callback control checks that ordinary cooperative
switch is not attempted in an exception and that the waiter still
later runs. It does not establish C exception-return nomination parity.
The existing condition-order witness also passed in both Dolphin modes.
The stock registered Wii-mode LWP probe passed all 301 checks.


No physical hardware was used. The doc-hidden driver critical-exit
helper requires the caller's live scheduler critical section and
consumes its saved IRQ state exactly once. This helper is exercised
through the direct queue calls, not verified as a standalone API.

## 2026-12-17 ordinary mutex unlock handoff

Pinned C `635e9e02` prepares the handoff without switching, publishes the
new owner, and only then checks global strictly higher-priority runnable
work if the old owner's effective priority dropped
(`tuxedo/sync.c:10–78,134–155`, `tuxedo/thread_priv.h:120–126`).
The previous Rust path could dispatch an unrelated ready thread during
priority restoration while the old owner was still published. With no
other ready thread it could instead fail to dispatch the transferred
waiter before returning.

Rust ordinary unlock now defers the donation updates through the wait-list
handoff, publishes the new owner and wakes it under the existing IRQ
mask, then uses the driver's ordinary self-demotion selection. It keeps
the strict comparison and does not nominate only the new owner: an
unrelated eligible thread can run after handoff if the new owner is
suspended. Ordinary lock, native condition sequencing, direct queues
and mailboxes retain their existing policies.

Identical inert Wii and GameCube Dolphin probes improved from 4/7 to
7/7. The donated waiter now runs before return when eligible; the
observer sees the new suspended owner (not the old owner), and with
both runnable the transferred higher-priority waiter runs first.
Uncontended, equal, lower and suspended-without-observer controls and
interrupt state restoration passed on both versions. The prior direct
queue and condition-order witnesses continue to pass in both modes. The
stock registered Wii-mode LWP probe passed 301 checks.
This does not qualify IRQ-return ordering, reentry, transitive multiple
mutex scenarios, or physical hardware.

### Caller-backed mailbox ordinary send handoff

Stock Wii C can run the selected strictly higher-priority receiver before
a successful KMailboxTrySend returns. Rust's caller-backed KMailbox
previously made that receiver ready without switching. The Rust send now
allows an ordinary-context switch to the selected, newly-ready and
unsuspended waiter after publication and after ending its mutable ring
borrow, when interrupts were enabled on entry. Calls entered with
interrupts masked, or from exception/IRQ context, remain wake-only.
Generic futex wake and its selection policy are unchanged. This changes
the documented Rust ordering only for this scoped ordinary send.

Exact pinned Wii C and Rust DOLs measured higher/equal/lower cases and
the delivered word, joins, empty/full/FIFO and wrap controls. Separate
Rust red/green controls verify wake-only when already masked, deferred
delivery from an inert local decrementer callback, suspended receiver
handling, and one two-waiter priority case. They do not establish
general C waiter order or reprioritization/ties, exception-return
phase, physical timing or full IRQ/GameCube parity.
