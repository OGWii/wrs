#![no_std]
#![no_main]

#[global_allocator]
static ALLOC: ogc_alloc::ArenaAllocator = ogc_alloc::ArenaAllocator::new();

const WIDTH: usize = 640;
const HEIGHT: usize = 480;
const WORDS: usize = WIDTH * HEIGHT / 2;
const GUARD: u32 = 0xcafeb00c;
const PAD: usize = 8;

#[repr(align(32))]
struct Guarded([u32; WORDS + 2 * PAD]);
static mut XFB: Guarded = Guarded([GUARD; WORDS + 2 * PAD]);

#[unsafe(no_mangle)]
pub extern "C" fn main(_: i32, _: *mut *mut u8) -> i32 {
    ogc_system::init();
    let guarded = unsafe { core::ptr::addr_of_mut!(XFB.0).cast::<u32>() };
    let xfb = unsafe { guarded.add(PAD) };
    let mut mode = ogc_video::sys::TV_NTSC_480_INT_DF;
    let init = unsafe {
        ogc_video::console_init_framebuffer(
            &mut mode,
            xfb.cast(),
            0,
            0,
            WIDTH as i32,
            HEIGHT as i32,
        )
    }
    .is_ok();
    ogc_system::report(format_args!("ANSI_CONSOLE_BEGIN init={init}\n"));
    if !init {
        return 94;
    }
    // Test owns the current framebuffer console; briefly retrieve its live instance.
    let current = unsafe {
        let current = ogc_video::console_select(core::ptr::null_mut());
        ogc_video::console_select(current);
        current
    };
    if current.is_null() {
        return 95;
    }
    // Pinned libogc 635e9e02 console.c:46–73; expected words from its C converter.
    let cases: &[(&[u8], bool, u32)] = &[
        (b"\x1b[38;2;0;255;0m", true, 0x9340_932e),
        (b"\x1b[48;2;255;0;0m", false, 0x535f_53e2),
        (b"\x1b[38;2;0;0;255m", true, 0x29e2_2971),
        (b"\x1b[48;2;128;128;128m", false, 0x8080_8080),
        (b"\x1b[38;2;0;0;0m", true, 0x1080_1080),
        (b"\x1b[48;2;255;255;255m", false, 0xf080_f080),
        (b"\x1b[38;5;67m", true, 0x7f97_7f6c),
        (b"\x1b[48;5;67m", false, 0x7f97_7f6c),
        (b"\x1b[38;2;16;240;16m", true, 0x9340_932e),
        (b"\x1b[48;2;15;241;15m", false, 0x9340_932e),
    ];
    let mut passed = 0;
    for (index, &(set, fg, expected)) in cases.iter().enumerate() {
        let prefix = b"\x1b[0m\x1b[1;1H";
        let glyph: &[u8] = if fg { b"\x1b[4m " } else { b" " };
        let writes = ogc_video::console_write(prefix) == Ok(prefix.len())
            && ogc_video::console_write(set) == Ok(set.len())
            && ogc_video::console_write(glyph) == Ok(glyph.len());
        let console = unsafe { &*current };
        let attr = if fg { console.fg } else { console.bg };
        let index_in_xfb = if fg { 14 * WIDTH / 2 } else { 0 };
        let pixels = (0..4)
            .all(|word| (unsafe { xfb.add(index_in_xfb + word).read_volatile() }) == expected);
        let ok = writes && attr == expected && pixels;
        passed += usize::from(ok);
        ogc_system::report(format_args!(
            "ANSI_CONSOLE_CASE index={index} ok={ok} attr={attr:08x} pixel={:08x} expected={expected:08x}\n",
            unsafe { xfb.add(index_in_xfb).read_volatile() }
        ));
    }
    let guards = (0..PAD).all(|i| unsafe {
        guarded.add(i).read_volatile() == GUARD
            && guarded.add(PAD + WORDS + i).read_volatile() == GUARD
    });
    let pass = guards && passed == cases.len();
    ogc_system::report(format_args!(
        "ANSI_CONSOLE pass={pass} cases={passed}/{} guards={guards}\n",
        cases.len()
    ));
    if pass { 0 } else { 94 }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ogc_system::report(format_args!("ANSI_CONSOLE_PANIC {info}\n"));
    loop {
        core::hint::spin_loop();
    }
}
