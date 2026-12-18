#![no_std]
#![no_main]
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed};
use lwbt_sys as bt;

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();
static CALLS: AtomicU32 = AtomicU32::new(0);
static STATUS: AtomicI32 = AtomicI32::new(99);
static NULL: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn observe(status: i32, data: *mut c_void) -> i32 {
    CALLS.fetch_add(1, Relaxed);
    STATUS.store(status, Relaxed);
    NULL.store(data.is_null(), Relaxed);
    bt::ERR_MEM
}

#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    ogc_system::init();
    let mut output = bt::PadNameInfo {
        bdaddr: bt::BdAddr { addr: [31; 6] },
        name: [0x5a; bt::BD_NAME_LEN],
    };
    // SAFETY: The output stays live through this synchronous call. Fresh process
    // never initializes BTE/WPAD or any adapter, so there is no actual submission.
    let status = unsafe { bt::read_remote_name(&mut output, Some(observe)) };
    let closed = status == bt::ERR_IF
        && STATUS.load(Relaxed) == bt::ERR_IF
        && CALLS.load(Relaxed) == 1
        && NULL.load(Relaxed)
        && output.bdaddr.addr == [31; 6]
        && output.name == [0x5a; bt::BD_NAME_LEN];
    let no_callback = bt::inquiry(2, 0, None) == bt::ERR_IF
        && bt::periodic_inquiry(2, 1, None) == bt::ERR_IF
        && bt::exit_periodic_inquiry() == bt::ERR_IF
        && CALLS.load(Relaxed) == 1;
    let checks = bt::dolphin_remote_name_projection_probe();
    let names = [
        "full_248",
        "embedded_nul",
        "short_padded",
        "failed_projection_unchanged",
    ];
    for (index, label) in names.into_iter().enumerate() {
        let passed = checks & (1 << index) != 0;
        ogc_system::report(format_args!("BTE_NAME_CHECK {label}={passed}\n"));
    }
    ogc_system::report(format_args!(
        "BTE_NAME_CHECK closed_name={closed} discovery_no_callback={no_callback}\n"
    ));
    ogc_system::report(format_args!(
        "BTE_NAME_RESULT mask={checks:x} closed={closed} discovery={no_callback}\n"
    ));
    i32::from(checks != 0xf || !closed || !no_callback)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("BTE_NAME_PANIC {info}\n"));
    loop {
        core::hint::spin_loop()
    }
}
