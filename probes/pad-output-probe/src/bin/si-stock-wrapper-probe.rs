#![no_std]
#![no_main]
use core::{
    ptr,
    sync::atomic::{
        AtomicU32,
        Ordering::{Acquire, Relaxed, Release},
    },
};
use ogc_si_sys as si;
const OLD_US: u64 = 20_000;
const NEW_US: u64 = 200_000;
const WAIT_US: u64 = 2_000_000;
const GUARD: u32 = 0xa5a5_a5a5;
static TX: [u32; 2] = [0; 2];
static mut REPLY: [[u32; 3]; 2] = [[GUARD; 3]; 2];
static SEEN: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static STATUS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static ORDER: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static SEQUENCE: AtomicU32 = AtomicU32::new(0);
static FOREIGN: AtomicU32 = AtomicU32::new(0);

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

unsafe extern "C" fn complete(chan: i32, status: u32) {
    let Ok(i) = usize::try_from(chan) else {
        FOREIGN.fetch_add(1, Relaxed);
        return;
    };
    if i >= 2 {
        FOREIGN.fetch_add(1, Relaxed);
        return;
    }
    STATUS[i].store(status, Relaxed);
    ORDER[i].store(SEQUENCE.fetch_add(1, Relaxed) + 1, Relaxed);
    SEEN[i].fetch_add(1, Release);
}
fn submit(i: usize, delay: u64) -> u32 {
    // Both static areas stay valid even after bounded observation timeout.
    let destination = unsafe { ptr::addr_of_mut!(REPLY[i][1]) };
    unsafe {
        si::transfer(
            i as i32,
            TX.as_ptr().add(i).cast(),
            1,
            destination.cast(),
            3,
            Some(complete),
            delay as u32,
        )
    }
}
fn idle() -> bool {
    si::busy() == 0 && (0..4).all(|i| si::is_chan_busy(i) == 0)
}
fn wait_for(ticks: u64, predicate: impl Fn() -> bool) -> bool {
    let start = ogc_lwp_sys::now_ticks();
    while ogc_lwp_sys::now_ticks().wrapping_sub(start) < ticks {
        if predicate() {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}
fn guard(i: usize) -> bool {
    // Only called after acquiring callback completion and observing no owner.
    unsafe { REPLY[i][0] == GUARD && REPLY[i][2] == GUARD && REPLY[i][1] & 0xff == 0xa5 }
}
fn report(label: &str, value: bool) {
    ogc_system::report(format_args!("SI_STOCK {label}={value}\n"));
}

#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    if ogc_system::init_checked().is_err() {
        ogc_system::report(format_args!("SI_STOCK_BLOCK runtime_init\n"));
        return 1;
    }
    #[cfg(si_candidate_reservations)]
    {
        let owners = si::si_diagnostic_reserved_slot_mask();
        ogc_system::report(format_args!("SI_STOCK_RESERVED_OWNERS mask={owners:x}\n"));
        if owners != 0xf {
            ogc_system::report(format_args!("SI_STOCK_BLOCK mixed_owner_startup\n"));
            return 1;
        }
    }
    ogc_system::report(format_args!("SI_STOCK_BOOT rust\n"));
    let rate = if unsafe { ogc_sys::sys_get_hollywood_revision() } == 0 {
        40_500_000
    } else {
        60_750_000
    };
    let ticks = |us: u64| us * rate / 1_000_000;
    let budget = ticks(WAIT_US);
    let seen = |i: usize| wait_for(budget, || SEEN[i].load(Acquire) > 0);
    let quiet = wait_for(budget, idle);
    if !quiet {
        ogc_system::report(format_args!("SI_STOCK_BLOCK initial_not_idle\n"));
        return 1;
    }
    let submitted;
    let repeat_init;
    {
        let _irq = ogc_sys::InterruptGuard::new();
        submitted = submit(0, 0) == 1;
        let was_active = si::busy() == 1;
        si::init();
        repeat_init =
            was_active && si::busy() == 1 && si::is_chan_busy(0) == 1 && SEEN[0].load(Relaxed) == 0;
    }
    let primed = submitted
        && seen(0)
        && submit(1, 0) == 1
        && seen(1)
        && wait_for(budget, idle)
        && (0..2).all(|i| STATUS[i].load(Relaxed) == 8 && SEEN[i].load(Acquire) == 1);
    if !primed {
        ogc_system::report(format_args!(
            "SI_STOCK_BLOCK prime_timeout_refusal_or_status\n"
        ));
        return 1;
    }
    let (a, b, active, waiting, unstarted);
    {
        let _irq = ogc_sys::InterruptGuard::new();
        for item in &SEEN {
            item.store(0, Relaxed);
        }
        SEQUENCE.store(0, Relaxed);
        a = submit(0, OLD_US);
        waiting = a == 1 && si::busy() == 0 && si::is_chan_busy(0) == 1;
        let start = ogc_lwp_sys::now_ticks();
        while ogc_lwp_sys::now_ticks().wrapping_sub(start) < ticks(OLD_US + 2_000) {
            core::hint::spin_loop();
        }
        b = submit(1, NEW_US);
        active = si::busy();
        unstarted = b == 1
            && active == 0
            && si::is_chan_busy(0) == 1
            && si::is_chan_busy(1) == 1
            && SEEN.iter().all(|item| item.load(Relaxed) == 0);
    }
    let finished = seen(0) && seen(1) && wait_for(budget, idle);
    let ordered = finished
        && FOREIGN.load(Relaxed) == 0
        && (0..2).all(|i| {
            SEEN[i].load(Acquire) == 1
                && STATUS[i].load(Relaxed) == 8
                && ORDER[i].load(Relaxed) == i as u32 + 1
        });
    let canaries = finished && guard(0) && guard(1);
    let cases = [
        ("initial_quiet", quiet),
        ("prime_no_response", primed),
        ("first_future_queued", waiting),
        ("future_no_scan", unstarted),
        ("terminal_idle", finished),
        ("ordered_once_no_response", ordered),
        ("rx_canaries", canaries),
        ("repeat_init_preserves_owner", repeat_init),
    ];
    let mut mask = 0;
    for (i, (label, pass)) in cases.into_iter().enumerate() {
        report(label, pass);
        mask |= u32::from(pass) << i;
    }
    ogc_system::report(format_args!(
        "SI_STOCK_RESULT mask={mask:02x} admitted={a},{b} busy_before_unlock={active}\n"
    ));
    i32::from(mask != 0xff)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("SI_STOCK_PANIC {info}\n"));
    loop {
        core::hint::spin_loop()
    }
}
