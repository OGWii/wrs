#![no_std]
#![no_main]
use ogc_system as sys;
#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();
fn write(stream: usize, data: &[u8]) -> Option<isize> {
    unsafe { sys::sys::sys_stdio_write(stream, data.as_ptr(), data.len()) }
}
static mut XFB: [u32; 640 * 480 / 2] = [0; 640 * 480 / 2];
#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    sys::init();
    let baseline = write(1, b"not enabled\n").is_none() && write(2, b"not enabled\n").is_none();
    let until = sys::time() + 2 * 60_750_000;
    let enabled = loop {
        if sys::console_enable_gecko(1, true) {
            break true;
        }
        if sys::time() >= until {
            break false;
        }
        core::hint::spin_loop();
    };
    let capture_ready = sys::time() + 60_750_000;
    while sys::time() < capture_ready {
        core::hint::spin_loop();
    }

    let x = b"SDK_MIRROR_STDOUT_SAFE\n";
    let y = b"SDK_MIRROR_STDERR_SAFE\n";
    let stdout = write(1, x) == Some(x.len() as isize);
    let stderr = write(2, y) == Some(y.len() as isize);
    let raw =
        sys::console_enable_gecko(1, false) && write(2, b"SDK_MIRROR_STDERR_RAW\n") == Some(22);
    let held = unsafe { ogc_exi::lock(1, ogc_exi::EXI_DEVICE_0, None) } != 0;
    let busy_result = if held { write(2, b"busy\n") } else { None };
    let unlocked = held && ogc_exi::unlock(1) != 0;
    let busy = held && unlocked && busy_result.is_some_and(|n| n < 0);
    let mut mode = ogc_video::sys::TV_NTSC_480_INT_DF;
    let screen_initialized = unsafe {
        ogc_video::console_init_framebuffer(
            &mut mode,
            core::ptr::addr_of_mut!(XFB).cast(),
            0,
            0,
            640,
            480,
        )
    }
    .is_ok();
    let both_bytes = b"SDK_MIRROR_SCREEN";
    let both_result = write(1, both_bytes) == Some(both_bytes.len() as isize);
    let (mut col, mut row) = (0, 0);
    ogc_video::console_get_position(&mut col, &mut row);
    let screen =
        screen_initialized && both_result && col == both_bytes.len() as i32 + 1 && row == 1;
    sys::stdio_report(false);
    let invalid = !sys::console_enable_gecko(2, true)
        && write(1, b"invalid\n").is_none()
        && write(2, b"GECKO_MIRROR_UART_STILL_ALIVE\n").is_some();
    let disabled = sys::console_enable_gecko(-1, true) && write(1, b"disabled\n").is_none();
    let pass =
        baseline && enabled && stdout && stderr && raw && busy && screen && invalid && disabled;
    sys::report(format_args!(
        "GECKO_MIRROR pass={pass} baseline={baseline} enabled={enabled} stdout={stdout} stderr={stderr} raw={raw} busy={busy} busy_result={busy_result:?} held={held} unlocked={unlocked} screen={screen} col={col} row={row} invalid={invalid} disabled={disabled}\n"
    ));
    if pass { 0 } else { 94 }
}
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    sys::report(format_args!("GECKO_MIRROR_PANIC {info}\n"));
    loop {
        core::hint::spin_loop();
    }
}
