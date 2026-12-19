use core::{
    arch::asm,
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicU32, Ordering::SeqCst},
};
use k::k_thread_set_switch_callback;
use ogc_system as sys;
use tuxedo_sys as k;

#[repr(align(32))]
struct Stack([u8; 16384]);
static mut ASTACK: Stack = Stack([0; 16384]);
static mut BSTACK: Stack = Stack([0; 16384]);
static mut A: k::KThread = k::KThread::empty();
static mut B: k::KThread = k::KThread::empty();
static mut FOREIGN: k::KThread = k::KThread::empty();
static FIRST: AtomicU32 = AtomicU32::new(0);
static CALLS: AtomicU32 = AtomicU32::new(0);
static MODE: AtomicU32 = AtomicU32::new(0);
static IRQ_OK: AtomicU32 = AtomicU32::new(0);
static FIRED: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn worker(arg: *mut c_void) -> isize {
    let which = arg as u32;
    let _ = FIRST.compare_exchange(0, which, SeqCst, SeqCst);
    (which + 40) as isize
}

unsafe extern "C" fn callback(next: *mut k::KThread) -> *mut k::KThread {
    if next != ptr::addr_of_mut!(A) || CALLS.fetch_add(1, SeqCst) != 0 {
        return next;
    }
    let msr: u32;
    unsafe { asm!("mfmsr {0}", out(reg) msr) };
    let ee_clear = msr & 0x8000 == 0;
    let decrementer = msr & 2 == 0;
    IRQ_OK.store(u32::from(ee_clear) | (u32::from(decrementer) << 1), SeqCst);
    match MODE.load(SeqCst) {
        1 | 3 | 4 | 5 => ptr::addr_of_mut!(B),
        2 => ptr::addr_of_mut!(FOREIGN),
        _ => ptr::null_mut(),
    }
}

unsafe extern "C" fn promote(_: *mut k::KTickTask) {
    FIRED.store(1, SeqCst);
    unsafe {
        k::k_thread_set_prio(ptr::addr_of_mut!(A), 20);
    }
}

fn run(mode: u32) -> bool {
    let a = ptr::addr_of_mut!(A);
    let b = ptr::addr_of_mut!(B);
    FIRST.store(0, SeqCst);
    CALLS.store(0, SeqCst);
    IRQ_OK.store(0, SeqCst);
    MODE.store(mode, SeqCst);
    FIRED.store(0, SeqCst);
    unsafe {
        k::k_thread_prepare(
            a,
            Some(worker),
            ptr::without_provenance_mut(1),
            ptr::addr_of_mut!(ASTACK.0).cast::<u8>().add(16384).cast(),
            100,
        );
        k::k_thread_prepare(
            b,
            Some(worker),
            ptr::without_provenance_mut(2),
            ptr::addr_of_mut!(BSTACK.0).cast::<u8>().add(16384).cast(),
            110,
        );
        if mode == 5 {
            k::k_thread_resume(b);
            assert_eq!(k::k_thread_join(b), 42);
            FIRST.store(0, SeqCst);
        }
        k::k_thread_resume(a);
        if mode != 3 && mode != 5 {
            k::k_thread_resume(b);
        }
        let mut timer = k::KTickTask {
            next: ptr::null_mut(),
            fn_: None,
            target: 0,
            period: 0,
        };
        if mode != 6 {
            k_thread_set_switch_callback(Some(callback));
        }
        if mode == 4 {
            k::k_tick_task_start(&mut timer, Some(promote), 10_000, 0);
            let limit = ogc_lwp_driver::now_ticks().wrapping_add(10_000_000);
            while FIRST.load(SeqCst) == 0
                && ogc_lwp_driver::now_ticks().wrapping_sub(limit) >> 63 != 0
            {
                core::hint::spin_loop();
            }
            k::k_tick_task_stop(&mut timer);
        } else {
            k::k_thread_set_prio(a, 20);
        }
        k_thread_set_switch_callback(None);
        let first = FIRST.load(SeqCst);
        let calls = CALLS.load(SeqCst);
        let irq = IRQ_OK.load(SeqCst);
        if mode == 3 {
            k::k_thread_resume(b);
        }
        let joined_a = k::k_thread_join(a);
        let joined_b = if mode == 5 { 42 } else { k::k_thread_join(b) };
        let expected = if mode == 1 || mode == 4 { 2 } else { 1 };
        let pass = first == expected
            && joined_a == 41
            && joined_b == 42
            && if mode == 6 {
                calls == 0
            } else {
                calls >= 1 && irq & 1 != 0
            }
            && (mode != 4 || (FIRED.load(SeqCst) == 1 && irq == 3));
        sys::report(format_args!(
            "SWITCH_CASE mode={mode} first={first} calls={calls} irq={irq} joins={joined_a},{joined_b} pass={pass}\n"
        ));
        pass
    }
}

use ogc_system_probe::probe_support::ProbeLogger;

pub fn run_all(logger: &mut ProbeLogger) {
    logger.section("TUXEDO NATIVE SWITCH CALLBACK");
    for (mode, label) in [
        (1, "cooperative replacement"),
        (2, "foreign replacement ignored"),
        (3, "suspended replacement ignored"),
        (4, "decrementer return replacement"),
        (5, "joined replacement ignored"),
        (6, "cleared callback"),
        (7, "null replacement ignored"),
    ] {
        logger.record(label, run(mode));
    }
}
