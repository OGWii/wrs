//! Development-only process wrapper. Enabled by `xtask build-dol --dev`.
use super::{cache, lwp};
use crate::dev_protocol::{self as protocol, Identity, LOG_CAPACITY, LogBuffer};
use core::{
    cell::UnsafeCell,
    ffi::{CStr, c_void},
    fmt::{self, Write},
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering},
};
use ogc_network::{POLLERR, POLLHUP, POLLIN, POLLNVAL, POLLOUT, sys as net};
#[path = "dev_net_start.rs"]
mod net_start;
#[path = "dev_stub.rs"]
mod stub_evidence;

const DEADLINE_STATUS: i32 = -124;
const STUB_BYTES: usize = 0x1800;
const REPORT_WRITE_TIMEOUT_MS: u64 = 3_000;
const FINAL_REPORT_ACK_TIMEOUT_MS: u64 = 1_000;
const REPORT_FINISH_TIMEOUT_MS: u64 = REPORT_WRITE_TIMEOUT_MS + FINAL_REPORT_ACK_TIMEOUT_MS + 500;
const REPORT_SEND_CHUNK: usize = 512;
struct Shared<T>(UnsafeCell<T>);
// Access is protected by LOG_LOCK, or published once before thread creation.
unsafe impl<T: Send> Sync for Shared<T> {}
static LOG: Shared<LogBuffer> = Shared(UnsafeCell::new(LogBuffer::new()));
static LOG_LOCK: AtomicBool = AtomicBool::new(false);
static LOST_CONTENTION: AtomicUsize = AtomicUsize::new(0);
static IDENTITY: Shared<Option<Identity>> = Shared(UnsafeCell::new(None));
static STUB: Shared<[u8; STUB_BYTES]> = Shared(UnsafeCell::new([0; STUB_BYTES]));
static STUB_SAVED: AtomicBool = AtomicBool::new(false);
static STATUS: AtomicI32 = AtomicI32::new(0);
static DEADLINE_EXPIRED: AtomicBool = AtomicBool::new(false);
static FINAL_READY: AtomicBool = AtomicBool::new(false);
static FINISHING: AtomicBool = AtomicBool::new(false);
static REPORT_DONE: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
// Only begin() owns this transition. STARTED prevents re-entry, and
// neither the reporter nor application threads exist during the sweep.
#[cfg(any(not(gamecube), test))]
static INHERITED_IOS_CLOSED: AtomicBool = AtomicBool::new(false);

#[cfg(any(not(gamecube), test))]
pub(super) fn inherited_ios_closed() -> bool {
    INHERITED_IOS_CLOSED.load(Ordering::Acquire)
}

#[cfg(not(gamecube))]
fn close_inherited_ios() -> Result<(), i32> {
    use ogc_ipc::FileCloseError::{Reply, Submission};

    for fd in super::inherited_ios_descriptors() {
        match fd.close_with_status() {
            Ok(()) | Err(Reply(ogc_ipc::IPC_EINVAL)) => continue,
            Err(Submission(_, rc) | Reply(rc)) => return Err(rc),
        }
    }
    Ok(())
}

#[unsafe(no_mangle)]
pub static OGC_DEV_STATE: AtomicU32 = AtomicU32::new(0);
/// First terminal outcome: the worker result, or -110 if handoff ended
/// the reporting window first. This does not signal worker retirement.
#[unsafe(no_mangle)]
pub static OGC_DEV_REPORT_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);
/// Current report operation, updated before each network call.
#[unsafe(no_mangle)]
pub static OGC_DEV_REPORT_STAGE: AtomicU32 = AtomicU32::new(0);
/// Result of the latest completed report operation.
#[unsafe(no_mangle)]
pub static OGC_DEV_REPORT_STEP_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);
/// Last completed entry stage. This is separate from OGC_DEV_STATE, whose
/// existing values describe recovery arming and return, not application entry.
/// 0=not entered, 1=entered, 2=system init returned, 3=arguments accepted,
/// 4=watchdog created, 5=recovery armed, 6=reporter created/application entry.
#[unsafe(no_mangle)]
pub static OGC_DEV_ENTRY_STAGE: AtomicU32 = AtomicU32::new(0);
/// Original entry error, or zero only after all entry work completed.
#[unsafe(no_mangle)]
pub static OGC_DEV_ENTRY_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);
/// Last reset event, its arguments, and retained DSP register observations.
/// A debugger can read these even after interrupts and reporting stop.
#[unsafe(no_mangle)]
pub static OGC_DEV_RESET_SEQUENCE: AtomicU32 = AtomicU32::new(0);
#[unsafe(no_mangle)]
pub static OGC_DEV_RESET_STAGE: AtomicU32 = AtomicU32::new(0);
#[unsafe(no_mangle)]
pub static OGC_DEV_RESET_PRIORITY: AtomicU32 = AtomicU32::new(0);
#[unsafe(no_mangle)]
pub static OGC_DEV_RESET_RESULT: AtomicI32 = AtomicI32::new(0);
#[unsafe(no_mangle)]
pub static OGC_DEV_RESET_DSP_CONTROL: AtomicU32 = AtomicU32::new(u32::MAX);
#[unsafe(no_mangle)]
pub static OGC_DEV_RESET_DSP_MAILBOX: AtomicU32 = AtomicU32::new(u32::MAX);
/// Zero means all 6 KiB in uncached memory match the saved caller stub at
/// the final handoff. -2 means no saved stub; -84 means a byte differs.
#[unsafe(no_mangle)]
pub static OGC_DEV_STUB_COMPARE_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);
#[unsafe(no_mangle)]
pub static OGC_DEV_STUB_ENTRY_WORD: AtomicU32 = AtomicU32::new(0);
/// Raw words at 0x80002f08 and 0x80002f0c. Older HBC stubs store their
/// configured title here; these values do not validate a title or stub format.
#[unsafe(no_mangle)]
pub static OGC_DEV_STUB_CONFIG_HIGH: AtomicU32 = AtomicU32::new(0);
#[unsafe(no_mangle)]
pub static OGC_DEV_STUB_CONFIG_LOW: AtomicU32 = AtomicU32::new(0);
/// SHA-1 of all 6 KiB saved from the caller, before any observer patch.
#[unsafe(no_mangle)]
pub static OGC_DEV_STUB_SHA1: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
#[unsafe(no_mangle)]
pub static OGC_DEV_STUB_HASH_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);
/// Raw address-load words and a decoded physical destination. -95 means
/// the sequence is unknown; a zero destination is not valid evidence then.
#[unsafe(no_mangle)]
pub static OGC_DEV_STUB_REAL_WORDS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
#[unsafe(no_mangle)]
pub static OGC_DEV_STUB_REAL_TARGET: AtomicU32 = AtomicU32::new(0);
#[unsafe(no_mangle)]
pub static OGC_DEV_STUB_REAL_RESULT: AtomicI32 = AtomicI32::new(i32::MIN);

fn save_stub_identity(image: &[u8; STUB_BYTES]) -> Result<(), i32> {
    let mut digest = [0; 20];
    let initialized = ogc_sha::init();
    let hashed = if initialized == 0 {
        ogc_sha::calculate(image, &mut digest)
    } else {
        initialized
    };
    if hashed == 0 {
        for (output, bytes) in OGC_DEV_STUB_SHA1.iter().zip(digest.as_chunks::<4>().0) {
            output.store(u32::from_be_bytes(*bytes), Ordering::Relaxed);
        }
    }
    OGC_DEV_STUB_HASH_RESULT.store(hashed, Ordering::Release);
    for (output, bytes) in OGC_DEV_STUB_REAL_WORDS
        .iter()
        .zip(image[0x24..0x2c].as_chunks::<4>().0)
    {
        output.store(u32::from_be_bytes(*bytes), Ordering::Relaxed);
    }
    let decoded = stub_evidence::real_destination(image);
    if let Ok(target) = decoded {
        OGC_DEV_STUB_REAL_TARGET.store(target, Ordering::Relaxed);
    }
    OGC_DEV_STUB_REAL_RESULT.store(decoded.err().unwrap_or(0), Ordering::Release);
    if hashed != 0 {
        return Err(hashed);
    }
    Ok(())
}

pub(super) fn record_reset(stage: u32, priority: u32, result: i32) {
    // Single-core critical section: publish one complete event without a lock,
    // allocation, scheduler operation, or network request. Preserve the MSR.
    let interrupt_state = super::irq::irq_disable();
    if stage == super::SYS_RESET_TRACE_RELOAD_STUB {
        // Read the physical backing memory through the uncached MEM1 alias.
        // A cached read could hide a missing writeback before instruction fetch.
        let stub = 0xc0001800 as *const u8;
        let mut result = -2;
        if STUB_SAVED.load(Ordering::Acquire) {
            result = 0;
            for index in 0..STUB_BYTES {
                // SAFETY: both complete stub regions have process lifetime.
                let matches =
                    unsafe { core::ptr::read_volatile(stub.add(index)) == (*STUB.0.get())[index] };
                if !matches {
                    result = -84;
                    break;
                }
            }
        }
        OGC_DEV_STUB_COMPARE_RESULT.store(result, Ordering::Relaxed);
        // SAFETY: aligned words in the same documented low-memory region.
        unsafe {
            OGC_DEV_STUB_ENTRY_WORD.store(core::ptr::read_volatile(stub.cast()), Ordering::Relaxed);
            OGC_DEV_STUB_CONFIG_HIGH.store(
                core::ptr::read_volatile(0xc0002f08 as *const u32),
                Ordering::Relaxed,
            );
            OGC_DEV_STUB_CONFIG_LOW.store(
                core::ptr::read_volatile(0xc0002f0c as *const u32),
                Ordering::Relaxed,
            );
        }
    }
    OGC_DEV_RESET_STAGE.store(stage, Ordering::Relaxed);
    OGC_DEV_RESET_PRIORITY.store(priority, Ordering::Relaxed);
    OGC_DEV_RESET_RESULT.store(result, Ordering::Relaxed);
    if stage == super::SYS_RESET_TRACE_DSP {
        OGC_DEV_RESET_DSP_CONTROL.store(result as u32, Ordering::Relaxed);
    } else if stage == super::SYS_RESET_TRACE_DSP_MAILBOX {
        OGC_DEV_RESET_DSP_MAILBOX.store(result as u32, Ordering::Relaxed);
    }
    OGC_DEV_RESET_SEQUENCE.fetch_add(1, Ordering::Release);
    super::irq::irq_restore(interrupt_state);
}
#[repr(align(32))]
struct Stack([u8; 32 * 1024]);
static mut WATCHDOG_STACK: Stack = Stack([0; 32 * 1024]);
static mut REPORT_STACK: Stack = Stack([0; 32 * 1024]);

pub fn capture(args: fmt::Arguments<'_>) {
    if LOG_LOCK
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        LOST_CONTENTION.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // SAFETY: this call owns LOG_LOCK until formatting is complete.
    let result = unsafe { (&mut *LOG.0.get()).write_fmt(args) };
    if result.is_err() {
        LOST_CONTENTION.fetch_add(1, Ordering::Relaxed);
    }
    LOG_LOCK.store(false, Ordering::Release);
}

/// Return the run and build identities accepted by the development wrapper.
pub fn run_identity() -> Option<(&'static str, &'static str)> {
    // SAFETY: IDENTITY is written once before application entry and never changed.
    let identity = unsafe { (&*IDENTITY.0.get()).as_ref()? };
    let run = core::str::from_utf8(&identity.run[..identity.run_len]).ok()?;
    let build = core::str::from_utf8(&identity.build).ok()?;
    Some((run, build))
}
fn snapshot(out: &mut [u8; LOG_CAPACITY]) -> Option<(usize, usize)> {
    if LOG_LOCK
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return None;
    }
    // SAFETY: this call owns LOG_LOCK; the buffer is copied before unlock.
    let log = unsafe { &*LOG.0.get() };
    out[..log.len].copy_from_slice(&log.bytes[..log.len]);
    let result = (log.len, log.lost);
    LOG_LOCK.store(false, Ordering::Release);
    Some(result)
}
fn now_ms() -> u64 {
    lwp::now_ticks() / (lwp::TICKS_PER_SECOND / 1000)
}
fn pause() {
    lwp::sleep_ticks(lwp::TICKS_PER_SECOND / 50);
}

fn report_step(stage: u32) {
    OGC_DEV_REPORT_STAGE.store(stage, Ordering::Release);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn __ogc_dev_begin(argc: i32, argv: *mut *mut u8) -> i32 {
    if STARTED.swap(true, Ordering::AcqRel) {
        return -16;
    }
    OGC_DEV_ENTRY_STAGE.store(1, Ordering::Release);
    // SAFETY: the runtime supplies the sheltered loader vector to this entry.
    let result = unsafe { begin(argc, argv) };
    OGC_DEV_ENTRY_RESULT.store(result, Ordering::Release);
    if result != 0 {
        // No reporter was created. Publish the actual startup failure so
        // exit does not wait for a worker that cannot run.
        finish_report(result);
        capture(format_args!(
            "FAIL dev entry stage={} error={result}\n",
            OGC_DEV_ENTRY_STAGE.load(Ordering::Acquire)
        ));
    }
    result
}

unsafe fn begin(argc: i32, argv: *mut *mut u8) -> i32 {
    if ogc_sys::hbc_reload_stub_present() {
        // SAFETY: the loader owns the documented 6 KiB low-memory stub area.
        unsafe {
            core::ptr::copy_nonoverlapping(
                0x80001800 as *const u8,
                STUB.0.get().cast::<u8>(),
                STUB_BYTES,
            );
        }
        STUB_SAVED.store(true, Ordering::Release);
        // SAFETY: published once here, before workers can read the saved image.
        if let Err(error) = save_stub_identity(unsafe { &*STUB.0.get() }) {
            return error;
        }
    }
    // The normal system initializer is idempotent. Arm after its scheduler and
    // IPC setup, before entering application code. No Rust heap is required.
    // SAFETY: Called from the runtime entry. A pre-initialized caller
    // (including the network probe) can already own live IOS descriptors.
    let owns_startup = unsafe { super::sys_init_once() };
    if !owns_startup && !super::SYS_RUNTIME_INIT_COMPLETED.load(Ordering::Acquire) {
        return -16;
    }
    OGC_DEV_ENTRY_STAGE.store(2, Ordering::Release);
    capture(format_args!("INFO dev system init returned\n"));
    if !(1..=64).contains(&argc) || argv.is_null() {
        return -22;
    }
    let mut args = [""; 64];
    for (index, argument) in args[..argc as usize].iter_mut().enumerate() {
        // SAFETY: argv is the runtime's sheltered loader vector and has argc entries.
        let pointer = unsafe { *argv.add(index) };
        if pointer.is_null() {
            return -22;
        }
        let bytes = unsafe { CStr::from_ptr(pointer.cast()) }.to_bytes();
        let Ok(text) = core::str::from_utf8(bytes) else {
            return -22;
        };
        *argument = text;
    }
    let identity = match protocol::parse(&args[..argc as usize]) {
        Ok(identity) => identity,
        Err(reason) => {
            capture(format_args!("FAIL dev arguments: {reason}\n"));
            return -22;
        }
    };
    // SAFETY: identity is published before either worker is created.
    unsafe {
        *IDENTITY.0.get() = Some(identity);
    }
    OGC_DEV_ENTRY_STAGE.store(3, Ordering::Release);
    let mut watchdog = 0;
    let result = unsafe {
        lwp::create_thread(
            &mut watchdog,
            Some(watchdog_worker),
            core::ptr::null_mut(),
            core::ptr::addr_of_mut!(WATCHDOG_STACK.0).cast(),
            32 * 1024,
            127,
        )
    };
    if result != 0 || watchdog == 0 {
        return if result != 0 { result } else { -1 };
    }
    OGC_DEV_ENTRY_STAGE.store(4, Ordering::Release);
    let arm_started = now_ms();
    while OGC_DEV_STATE.load(Ordering::Acquire) != 1 {
        if now_ms().wrapping_sub(arm_started) >= 1000 {
            return -110;
        }
        pause();
    }
    OGC_DEV_ENTRY_STAGE.store(5, Ordering::Release);
    capture(format_args!(
        "INFO dev_recovery=armed deadline_ms={} loader_stub={}\n",
        identity.deadline_ms,
        STUB_SAVED.load(Ordering::Acquire)
    ));
    // The watchdog must cover IOS close. The reporter must not acquire
    // /dev/net/ip/top until inherited descriptors have been released.
    #[cfg(not(gamecube))]
    if let Err(error) = net_start::prepare_reporter_ios(
        owns_startup && super::SYS_RUNTIME_IS_WII.load(Ordering::Acquire),
        &INHERITED_IOS_CLOSED,
        close_inherited_ios,
    ) {
        return error;
    }
    let mut reporter = 0;
    let result = unsafe {
        lwp::create_thread(
            &mut reporter,
            Some(report_worker),
            core::ptr::null_mut(),
            core::ptr::addr_of_mut!(REPORT_STACK.0).cast(),
            32 * 1024,
            126,
        )
    };
    if result != 0 || reporter == 0 {
        return if result != 0 { result } else { -1 };
    }
    OGC_DEV_ENTRY_STAGE.store(6, Ordering::Release);
    capture(format_args!("INFO dev application entry ready\n"));
    0
}

/// Complete one process result, give reporting a bounded window, and restore
/// the launching channel's stub before the existing runtime exit route uses it.
pub fn finish(status: i32) {
    if !STARTED.load(Ordering::Acquire) {
        return;
    }
    if FINISHING.swap(true, Ordering::AcqRel) {
        // A deadline can interrupt normal finish while reporting is stalled.
        // Its exit still needs the original caller stub, even when the first
        // finisher cannot make further progress.
        restore_loader_stub();
        return;
    }
    // The first finisher owns both the result and its terminal log. All
    // signed application results, including i32::MIN, are valid.
    let expired = OGC_DEV_STATE.load(Ordering::Acquire) == 2;
    STATUS.store(status, Ordering::Relaxed);
    DEADLINE_EXPIRED.store(expired, Ordering::Relaxed);
    FINAL_READY.store(true, Ordering::Release);
    let started = now_ms();
    while !REPORT_DONE.load(Ordering::Acquire)
        && now_ms().wrapping_sub(started) < REPORT_FINISH_TIMEOUT_MS
    {
        pause();
    }
    restore_loader_stub();
}

fn restore_loader_stub() {
    // Both normal finish and an interrupting watchdog end the reporting
    // window here. Do not mark a still-running worker as done.
    if OGC_DEV_ENTRY_STAGE.load(Ordering::Acquire) == 6 && !REPORT_DONE.load(Ordering::Acquire) {
        net_start::publish_report_result(&OGC_DEV_REPORT_RESULT, -110);
    }
    // This single-core critical section prevents two exit workers from writing
    // the stub concurrently. It contains no sleep, allocation, or IOS request.
    let interrupt_state = super::irq::irq_disable();
    if STUB_SAVED.load(Ordering::Acquire) {
        // SAFETY: the saved loader bytes have process lifetime; exit owns this
        // low-memory area and restores the complete original image.
        unsafe {
            core::ptr::copy_nonoverlapping(
                STUB.0.get().cast::<u8>(),
                0x80001800 as *mut u8,
                STUB_BYTES,
            );
            cache::dc_flush_range((0x80001800 as *const u8).cast(), STUB_BYTES as u32);
            cache::ic_invalidate_range((0x80001800 as *const u8).cast(), STUB_BYTES as u32);
            // ic_invalidate_range is the asynchronous icbi range primitive.
            // Complete invalidation and discard prefetched instructions before
            // advertising the restored executable image as ready for handoff.
            cache::sync();
            cache::ic_sync();
        }
    }
    OGC_DEV_STATE.store(3, Ordering::Release);
    super::irq::irq_restore(interrupt_state);
}
#[unsafe(no_mangle)]
pub extern "C" fn __ogc_dev_end(status: i32) {
    finish(status);
}

unsafe extern "C" fn watchdog_worker(_: *mut c_void) -> *mut c_void {
    let identity = unsafe { (*IDENTITY.0.get()).expect("identity published before workers") };
    let started = now_ms();
    OGC_DEV_STATE.store(1, Ordering::Release);
    while now_ms().wrapping_sub(started) < u64::from(identity.deadline_ms) {
        pause();
    }
    OGC_DEV_STATE.store(2, Ordering::Release);
    super::sys_exit_to_loader(DEADLINE_STATUS)
}

fn checked(result: i32) -> Result<(), i32> {
    if result < 0 { Err(result) } else { Ok(()) }
}

// net_init can reuse a process-wide service or publish one to the application.
// The reporter owns only its socket. Keep an earlier operation error on close.
fn close_report_socket<T>(socket: i32, result: Result<T, i32>) -> Result<T, i32> {
    let close = net::net_close(socket);
    if close < 0 {
        capture(format_args!("FAIL dev socket cleanup error={close}\n"));
        return result.and(Err(close));
    }
    result
}

fn connect(identity: &Identity) -> Result<i32, i32> {
    // The development DOL boots directly, so initialize NWC24 and the IOS
    // socket service instead of assuming an HBC process already started them.
    report_step(1);
    let mut contended = false;
    let initialized = net_start::wait_for_report_network(
        || {
            let result = net::net_init();
            OGC_DEV_REPORT_STEP_RESULT.store(result, Ordering::Release);
            result
        },
        now_ms,
        || {
            if !contended {
                contended = true;
                capture(format_args!("INFO dev network admission busy; retrying\n"));
            }
            pause();
        },
    );
    OGC_DEV_REPORT_STEP_RESULT.store(initialized, Ordering::Release);
    report_step(2);
    checked(initialized)?;
    report_step(3);
    // Select the default TCP protocol for an IPv4 stream socket.
    let socket = net::net_socket(net::AF_INET, net::SOCK_STREAM, 0);
    OGC_DEV_REPORT_STEP_RESULT.store(socket, Ordering::Release);
    checked(socket)?;
    report_step(4);
    let result = (|| {
        let mut address = net::SockaddrIn {
            sin_len: 16,
            sin_family: net::AF_INET as u8,
            sin_port: identity.port.to_be(),
            sin_addr: net::InAddr {
                s_addr: u32::from_be_bytes(identity.host).to_be(),
            },
            sin_zero: [0; 8],
        };
        // IOS can reject SO_ERROR. Connect in the report worker before
        // enabling nonblocking writes. The recovery watchdog runs independently.
        report_step(6);
        let code =
            unsafe { net::net_connect(socket, (&mut address as *mut net::SockaddrIn).cast(), 16) };
        OGC_DEV_REPORT_STEP_RESULT.store(code, Ordering::Release);
        checked(code)?;
        report_step(5);
        let configured = net::net_fcntl(socket, net::F_SETFL, net::O_NONBLOCK);
        OGC_DEV_REPORT_STEP_RESULT.store(configured, Ordering::Release);
        checked(configured)?;
        Ok(())
    })();
    if let Err(error) = result {
        return close_report_socket(socket, Err(error));
    }
    report_step(11);
    Ok(socket)
}
// A pending IOS request is retriable. The caller still owns its timeout,
// backoff, and the relative priority of readiness and terminal events.
fn poll_report_socket(socket: i32, events: u32) -> Result<Option<u32>, i32> {
    let mut descriptor = net::PollSd {
        socket,
        events,
        revents: 0,
    };
    // SAFETY: The descriptor is writable for this one synchronous poll.
    let ready = unsafe { net::net_poll(&mut descriptor, 1, 0) };
    OGC_DEV_REPORT_STEP_RESULT.store(ready, Ordering::Release);
    if ready == -6 {
        return Ok(None);
    }
    checked(ready)?;
    Ok(Some(descriptor.revents))
}

fn write_all(socket: i32, mut bytes: &[u8], started: u64, segment: u32) -> Result<(), i32> {
    while !bytes.is_empty() {
        if now_ms().wrapping_sub(started) >= REPORT_WRITE_TIMEOUT_MS {
            return Err(-110);
        }
        let poll_stage = 20 + segment * 2;
        report_step(poll_stage);
        let Some(events) = poll_report_socket(socket, POLLOUT as u32)? else {
            pause();
            continue;
        };
        if events & (POLLERR | POLLHUP | POLLNVAL) as u32 != 0 {
            return Err(-32);
        }
        if events & POLLOUT as u32 == 0 {
            pause();
            continue;
        }
        report_step(poll_stage + 1);
        let offered = bytes.len().min(REPORT_SEND_CHUNK);
        // SAFETY: the offered prefix is readable for the synchronous send.
        let count = unsafe {
            net::net_send(
                socket,
                bytes.as_ptr().cast(),
                offered as i32,
                net::MSG_DONTWAIT,
            )
        };
        OGC_DEV_REPORT_STEP_RESULT.store(count, Ordering::Release);
        if !protocol::advance_report_send(&mut bytes, offered, count)? {
            pause();
        }
    }
    Ok(())
}
fn finish_report(status: i32) {
    net_start::publish_report_result(&OGC_DEV_REPORT_RESULT, status);
    REPORT_DONE.store(true, Ordering::Release);
}

unsafe extern "C" fn report_worker(_: *mut c_void) -> *mut c_void {
    let identity = unsafe { (*IDENTITY.0.get()).expect("identity published before workers") };
    let result = run_reporter(&identity);
    finish_report(result.err().unwrap_or(0));
    core::ptr::null_mut()
}

// Keep the terminal lines in the final snapshot even if application output
// filled the log. Account for each byte displaced, including a line break.
fn append_exit(
    bytes: &mut [u8; LOG_CAPACITY],
    length: usize,
    lost: usize,
    status: i32,
    expired: bool,
) -> Result<(usize, usize), i32> {
    let deadline = if expired {
        "FAIL dev application deadline expired\n"
    } else {
        ""
    };
    let mut tail = LogBuffer::<96>::new();
    writeln!(tail, "{deadline}INFO dev main exit status={status}").map_err(|_| -22)?;
    if tail.lost != 0 {
        return Err(-75);
    }
    let mut kept = length.min(bytes.len() - tail.len);
    let end = kept + tail.len;
    bytes[kept..end].copy_from_slice(&tail.bytes[..tail.len]);
    if kept < length && kept > 0 && bytes[kept - 1] != b'\n' {
        kept -= 1;
        bytes[kept] = b'\n';
    }
    Ok((end, lost.saturating_add(length - kept)))
}

fn run_reporter(identity: &Identity) -> Result<(), i32> {
    let socket = connect(identity)?;
    let result = (|| {
        let mut bytes = [0u8; LOG_CAPACITY];
        let mut cursor = 0;
        let mut sequence = 1;
        let mut heartbeat = now_ms();
        loop {
            // Only a snapshot taken after publication can be final.
            let ready = FINAL_READY.load(Ordering::Acquire);
            if let Some((length, lost)) = snapshot(&mut bytes) {
                let started = now_ms();
                if ready {
                    let status = STATUS.load(Ordering::Relaxed);
                    let expired = DEADLINE_EXPIRED.load(Ordering::Relaxed);
                    let (length, lost) = append_exit(&mut bytes, length, lost, status, expired)?;
                    report_step(14);
                    let mut final_segment = 4u32;
                    protocol::write_final_report(
                        identity,
                        &bytes[..length],
                        lost,
                        LOST_CONTENTION.load(Ordering::Relaxed),
                        if expired { DEADLINE_STATUS } else { status },
                        |part| {
                            let segment = final_segment;
                            final_segment = final_segment.wrapping_add(1);
                            write_all(socket, part, started, segment)
                        },
                    )?;
                    if identity.report_ack_required {
                        report_step(38);
                        wait_final_report_ack(socket)?;
                        report_step(39);
                    }
                    return Ok(());
                }
                if FINAL_READY.load(Ordering::Acquire) {
                    continue;
                }
                if length > cursor || now_ms().wrapping_sub(heartbeat) >= 1000 {
                    let delta = if length > cursor {
                        &bytes[cursor..length]
                    } else {
                        b"INFO dev report worker alive; application progress not measured\n"
                            .as_slice()
                    };
                    let header = protocol::progress_header(identity, sequence, delta.len());
                    report_step(12);
                    write_all(socket, &header, started, 0)?;
                    report_step(13);
                    write_all(socket, &identity.run[..identity.run_len], started, 1)?;
                    write_all(socket, &identity.build, started, 2)?;
                    write_all(socket, delta, started, 3)?;
                    cursor = length;
                    sequence = sequence.wrapping_add(1);
                    heartbeat = now_ms();
                }
            }
            pause();
        }
    })();
    close_report_socket(socket, result)
}

fn wait_final_report_ack(socket: i32) -> Result<(), i32> {
    let started = now_ms();
    let mut acknowledgement = [0; protocol::FINAL_REPORT_ACK.len()];
    let mut received = 0;
    let in_time = || now_ms().wrapping_sub(started) < FINAL_REPORT_ACK_TIMEOUT_MS;
    while in_time() {
        let Some(events) = poll_report_socket(socket, POLLIN as u32)? else {
            pause();
            continue;
        };
        if events & POLLIN as u32 != 0 {
            // The synchronous IOS poll can finish after the deadline.
            if !in_time() {
                break;
            }
            let remaining = acknowledgement.len() - received;
            // SAFETY: The destination covers the remaining acknowledgement
            // bytes, and the socket is live until the reporter closes it.
            let count = unsafe {
                net::net_recv(
                    socket,
                    acknowledgement[received..].as_mut_ptr().cast(),
                    remaining as i32,
                    net::MSG_DONTWAIT,
                )
            };
            OGC_DEV_REPORT_STEP_RESULT.store(count, Ordering::Release);
            if count == -6 {
                pause();
                continue;
            }
            if count < 0 {
                return Err(count);
            }
            if count == 0 {
                return Err(-32);
            }
            if count as usize > remaining {
                return Err(-22);
            }
            received += count as usize;
            if received == acknowledgement.len() {
                if acknowledgement != protocol::FINAL_REPORT_ACK {
                    return Err(-71);
                }
                return if in_time() { Ok(()) } else { Err(-110) };
            }
            // A short read can leave more bytes queued. Poll again before
            // backing off. Each such retry consumes at least one ACK byte.
            continue;
        } else if events & (POLLERR | POLLHUP | POLLNVAL) as u32 != 0 {
            return Err(-32);
        }
        pause();
    }
    Err(-110)
}
