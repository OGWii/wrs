#![no_std]
#![no_main]
use core::{
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};
use ogc_lwp_sys as lwp;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

#[repr(align(32))]
struct Workspace([u8; 4 * 128]);
static mut WORKSPACE: Workspace = Workspace([0; 4 * 128]);
static ATTEMPTS: AtomicU32 = AtomicU32::new(0);
static FREED: AtomicU32 = AtomicU32::new(0);

unsafe fn allocate(size: usize) -> *mut u8 {
    let slot = ATTEMPTS.fetch_add(1, Ordering::Relaxed) as usize;
    if slot >= 4 || size == 0 || size > 128 {
        return ptr::null_mut();
    }
    unsafe { ptr::addr_of_mut!(WORKSPACE.0).cast::<u8>().add(slot * 128) }
}

unsafe fn release(p: *mut u8, size: usize) {
    let start = unsafe { ptr::addr_of_mut!(WORKSPACE.0) } as usize;
    let offset = (p as usize).wrapping_sub(start);
    if offset < 512 && offset.is_multiple_of(128) && size != 0 && size <= 128 {
        FREED.fetch_or(1 << (offset / 128), Ordering::Relaxed);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    // Bare SDK startup already installed the IRQ vector. Initialize only LWP;
    // avoid ogc_system::init(), which initializes SI and other devices.
    lwp::initialize();
    lwp::set_workspace_allocator(Some(allocate), Some(release));
    unsafe { ogc_sys::enable_runtime_interrupts() };
    let mask = unsafe { ogc_si_sys::si_diagnostic_reserved_alarms() };
    let attempts = ATTEMPTS.load(Ordering::Relaxed);
    let freed = FREED.load(Ordering::Relaxed);
    lwp::set_workspace_allocator(None, None);
    let allocation_free_arms = attempts == 4 && freed == 0xf;
    for (bit, label) in [
        "reserved_lifetime",
        "immediate_due",
        "future_no_scan",
        "owned_alarm",
        "crossed_busy_completion_scan",
        "crossed_idle_delivered",
        "one_shot",
        "gc_zero_one_two_tick_plan",
        "wii_zero_one_two_tick_plan",
        "zero_delay_real_wake_before_nominal_projection",
    ]
    .into_iter()
    .enumerate()
    {
        let passed = (mask & (1 << bit)) != 0;
        ogc_system::report(format_args!("SI_RESERVED_ALARM {label}={passed}\n"));
    }
    ogc_system::report(format_args!(
        "SI_RESERVED_ALARM_RESULT mask={mask:02x} allocation_free_arms={allocation_free_arms}\n"
    ));
    i32::from(mask != 0x3ff || !allocation_free_arms)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("SI_RESERVED_ALARM_PANIC {info}\n"));
    loop {
        core::hint::spin_loop()
    }
}
