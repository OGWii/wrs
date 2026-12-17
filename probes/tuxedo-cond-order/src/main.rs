#![no_std]
#![no_main]

use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};
use ogc_lwp_driver as driver;
use ogc_system as sys;
use tuxedo_sys as tux;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

static SIGNALS: AtomicU32 = AtomicU32::new(0);
const TIMER: usize = 0x5511;

unsafe fn irq_signal(arg: *mut c_void) {
    SIGNALS.fetch_add(1, Ordering::SeqCst);
    unsafe { tux::k_cond_var_signal(arg.cast()) };
}

fn timed(timeout: u64, signal_after: u64) -> (bool, bool, u32, u64) {
    let mut mutex = tux::KMutex::default();
    let mut cv = tux::KCondVar::default();
    SIGNALS.store(0, Ordering::SeqCst);
    unsafe {
        tux::k_mutex_lock(&mut mutex);
        if driver::timer_start(
            TIMER,
            Some(irq_signal),
            ptr::from_mut(&mut cv).cast(),
            signal_after,
            0,
        ) != 0
        {
            return (false, false, 0, 0);
        }
        let start = driver::now_ticks();
        let signaled = tux::k_cond_var_wait_timeout_ticks(&mut cv, &mut mutex, timeout);
        let elapsed = driver::now_ticks().wrapping_sub(start);
        let callbacks = SIGNALS.load(Ordering::SeqCst);
        driver::timer_cancel(TIMER);
        let owner = tux::k_mutex_is_locked_by_current_thread(&mut mutex);
        tux::k_mutex_unlock(&mut mutex);
        (signaled, owner, callbacks, elapsed)
    }
}

fn untimed_control() -> bool {
    let mut mutex = tux::KMutex::default();
    let mut cv = tux::KCondVar::default();
    SIGNALS.store(0, Ordering::SeqCst);
    unsafe {
        tux::k_mutex_lock(&mut mutex);
        if driver::timer_start(
            TIMER,
            Some(irq_signal),
            ptr::from_mut(&mut cv).cast(),
            120_000,
            0,
        ) != 0
        {
            return false;
        }
        tux::k_cond_var_wait(&mut cv, &mut mutex);
        driver::timer_cancel(TIMER);
        let pass = tux::k_mutex_is_locked_by_current_thread(&mut mutex)
            && SIGNALS.load(Ordering::SeqCst) == 1;
        tux::k_mutex_unlock(&mut mutex);
        pass
    }
}

#[repr(align(32))]
struct WorkerStack([u8; 8192]);
static mut DONOR_STACK: WorkerStack = WorkerStack([0; 8192]);
static mut NOTIFIER_STACK: WorkerStack = WorkerStack([0; 8192]);
static ORDER: AtomicU32 = AtomicU32::new(0);

struct SignalFixture {
    cv: *mut tux::KCondVar,
    mutex: *mut tux::KMutex,
    main: *mut tux::KThread,
}

unsafe extern "C" fn donate(arg: *mut c_void) -> isize {
    let mutex = arg.cast::<tux::KMutex>();
    unsafe { tux::k_mutex_lock(mutex) };
    let owned = unsafe { tux::k_mutex_is_locked_by_current_thread(mutex) };
    unsafe { tux::k_mutex_unlock(mutex) };
    if owned { 17 } else { -1 }
}

unsafe extern "C" fn notify(arg: *mut c_void) -> isize {
    let fixture = unsafe { &*arg.cast::<SignalFixture>() };
    let order = unsafe {
        u32::from((*fixture.main).state == tux::KTHR_STATE_WAITING)
            | (u32::from((*fixture.mutex).owner != fixture.main) << 1)
    };
    ORDER.store(4 | order, Ordering::SeqCst);
    unsafe { tux::k_cond_var_signal(fixture.cv) };
    23
}

fn contention() -> (bool, bool, u32) {
    let mut cv = tux::KCondVar::default();
    let mut mutex = tux::KMutex::default();
    let mut donor = tux::KThread::default();
    let mut notifier = tux::KThread::default();
    let main = tux::k_thread_get_self();
    let mut fixture = SignalFixture {
        cv: &mut cv,
        mutex: &mut mutex,
        main,
    };
    ORDER.store(0, Ordering::SeqCst);
    unsafe {
        let old_prio = (*main).baseprio;
        tux::k_thread_set_prio(main, 0x50);
        tux::k_mutex_lock(&mut mutex);
        tux::k_thread_prepare(
            &mut donor,
            Some(donate),
            ptr::from_mut(&mut mutex).cast(),
            ptr::addr_of_mut!(DONOR_STACK.0)
                .cast::<u8>()
                .add(8192)
                .cast(),
            0x18,
        );
        tux::k_thread_prepare(
            &mut notifier,
            Some(notify),
            ptr::from_mut(&mut fixture).cast(),
            ptr::addr_of_mut!(NOTIFIER_STACK.0)
                .cast::<u8>()
                .add(8192)
                .cast(),
            0x30,
        );
        tux::k_thread_resume(&mut donor);
        driver::sleep_ticks(120_000);
        let staged = donor.state == tux::KTHR_STATE_WAITING_MUTEX
            && (*main).prio == 0x18
            && mutex.owner == main;
        let irq = driver::critical_enter();
        tux::k_thread_resume(&mut notifier);
        let pending = ORDER.load(Ordering::SeqCst) == 0;
        let signaled = tux::k_cond_var_wait_timeout_ticks(&mut cv, &mut mutex, 1_000_000);
        let owner = tux::k_mutex_is_locked_by_current_thread(&mut mutex);
        let prio_restored = (*main).prio == 0x50;
        driver::critical_exit(irq);
        tux::k_mutex_unlock(&mut mutex);
        let a = tux::k_thread_join(&mut donor);
        let b = tux::k_thread_join(&mut notifier);
        tux::k_thread_set_prio(main, old_prio);
        (
            signaled,
            staged && pending && owner && prio_restored && a == 17 && b == 23,
            ORDER.load(Ordering::SeqCst),
        )
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    sys::init();
    sys::set_timeslice(0);
    let zero = timed(0, 200_000);
    let standard_timeout = timed(60_000, 300_000);
    let ordinary_signal = timed(300_000, 60_000);
    let untimed = untimed_control();
    let shortest_timeout = timed(1, 300_000);
    let contention = contention();
    let controls = !zero.0
        && zero.1
        && zero.2 == 0
        && zero.3 < 50_000
        && !standard_timeout.0
        && standard_timeout.1
        && standard_timeout.2 == 0
        && (60_000..90_000).contains(&standard_timeout.3)
        && ordinary_signal.0
        && ordinary_signal.1
        && ordinary_signal.2 == 1
        && untimed;
    let pass = controls
        && contention == (true, true, 7)
        && !shortest_timeout.0
        && shortest_timeout.1
        && shortest_timeout.2 == 0
        && shortest_timeout.3 < 50_000;
    sys::report(format_args!(
        "NATIVE_COND_ORDER pass={pass} controls={controls} shortest={shortest_timeout:?} zero={zero:?} timeout={standard_timeout:?} signaled={ordinary_signal:?} untimed={untimed} contention={contention:?}\n"
    ));
    if pass { 0 } else { 1 }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
