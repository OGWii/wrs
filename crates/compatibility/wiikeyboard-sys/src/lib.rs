#![no_std]

extern crate alloc;
#[cfg(not(target_arch = "powerpc"))]
compile_error!(
    "This crate targets Wii/GameCube PowerPC only. Use the powerpc-nintendo-none target."
);

use alloc::collections::VecDeque;
use core::cell::UnsafeCell;
use core::ffi::c_char;
#[cfg(target_arch = "powerpc")]
use core::ffi::c_void;
#[cfg(target_arch = "powerpc")]
mod symbol_tables;

use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU16, Ordering};

#[cfg(target_arch = "powerpc")]
use ogc_lwp_sys as lwp;
#[cfg(target_arch = "powerpc")]
use ogc_usb as usb;
pub const IPC_OK: i32 = 0;
pub const IPC_ENOHEAP: i32 = -5;

pub const MOD_SHIFT_L: u16 = 1 << 0;
pub const MOD_SHIFT_R: u16 = 1 << 1;
pub const MOD_SHIFTLOCK: u16 = 1 << 2;
pub const MOD_CAPSLOCK: u16 = 1 << 3;
pub const MOD_CONTROL_L: u16 = 1 << 4;
pub const MOD_CONTROL_R: u16 = 1 << 5;
pub const MOD_META_L: u16 = 1 << 6;
pub const MOD_META_R: u16 = 1 << 7;
pub const MOD_MODESHIFT: u16 = 1 << 8;
pub const MOD_NUMLOCK: u16 = 1 << 9;
pub const MOD_COMPOSE: u16 = 1 << 10;
pub const MOD_HOLDSCREEN: u16 = 1 << 11;
pub const MOD_COMMAND: u16 = 1 << 12;
pub const MOD_COMMAND1: u16 = 1 << 13;
pub const MOD_COMMAND2: u16 = 1 << 14;
pub const MOD_MODELOCK: u16 = 1 << 15;

pub const KS_F1: u16 = 0xf340;
pub const KS_F2: u16 = 0xf341;
pub const KS_F3: u16 = 0xf342;
pub const KS_F4: u16 = 0xf343;
pub const KS_F5: u16 = 0xf344;
pub const KS_F6: u16 = 0xf345;
pub const KS_F7: u16 = 0xf346;
pub const KS_F8: u16 = 0xf347;
pub const KS_F9: u16 = 0xf348;
pub const KS_F10: u16 = 0xf349;
pub const KS_F11: u16 = 0xf34a;
pub const KS_F12: u16 = 0xf34b;
pub const KS_F13: u16 = 0xf34c;
pub const KS_F14: u16 = 0xf34d;
pub const KS_F15: u16 = 0xf34e;
pub const KS_F16: u16 = 0xf34f;
pub const KS_F17: u16 = 0xf350;
pub const KS_F18: u16 = 0xf351;
pub const KS_F19: u16 = 0xf352;
pub const KS_F20: u16 = 0xf353;

const KS_LOWER_F1: u16 = 0xf300;
const KS_LOWER_F20: u16 = KS_LOWER_F1 + (KS_F20 - KS_F1);

// Modifier and lock keysyms from wsksymdef.h. Keep the event values aligned
// with ukbd_keydesc_us in libogc's ukbdmap.c.
const KS_SHIFT_L: u16 = 0xf101;
const KS_SHIFT_R: u16 = 0xf102;
const KS_CONTROL_L: u16 = 0xf103;
const KS_CONTROL_R: u16 = 0xf104;
const KS_CAPS_LOCK: u16 = 0xf105;
const KS_ALT_L: u16 = 0xf107;
const KS_ALT_R: u16 = 0xf108;
const KS_NUM_LOCK: u16 = 0xf10b;
const KS_HOLD_SCREEN: u16 = 0xf10c;
const KS_CMD2: u16 = 0xf10f;
const KS_META_L: u16 = 0xf110;
const KS_META_R: u16 = 0xf111;

pub const KEYBOARD_CONNECTED: i32 = 0;
pub const KEYBOARD_DISCONNECTED: i32 = 1;
pub const KEYBOARD_PRESSED: i32 = 2;
pub const KEYBOARD_RELEASED: i32 = 3;

pub const USBKEYBOARD_PRESSED: i32 = 0;
pub const USBKEYBOARD_RELEASED: i32 = 1;
pub const USBKEYBOARD_DISCONNECTED: i32 = 2;

pub const USBKEYBOARD_LEDNUM: i32 = 0;
pub const USBKEYBOARD_LEDCAPS: i32 = 1;
pub const USBKEYBOARD_LEDSCROLL: i32 = 2;

const MAX_SCAN_KEYS: usize = 6;
const KEY_ERROR: u8 = 0x01;

pub type KeyPressCallback = Option<unsafe extern "C" fn(symbol: c_char)>;
pub type EventCallback = Option<unsafe extern "C" fn(event: UsbKeyboardEvent)>;

#[repr(C)]
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq)]
pub struct KeyboardEvent {
    pub type_: i32,
    pub modifiers: u16,
    pub keycode: u8,
    pub symbol: u16,
}

#[repr(C)]
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq)]
pub struct UsbKeyboardEvent {
    pub type_: i32,
    pub key_code: u8,
}

#[derive(Copy, Clone, Default)]
struct ScanSnapshot {
    modifiers: u16,
    keycodes: [u8; MAX_SCAN_KEYS],
}

#[cfg(target_arch = "powerpc")]
#[repr(align(32))]
struct UsbKeyboardByte([u8; 1]);

#[cfg(target_arch = "powerpc")]
#[repr(align(32))]
struct UsbKeyboardReport([u8; 8]);

static USB_INITIALIZED: AtomicBool = AtomicBool::new(false);
static USB_CONNECTED: AtomicBool = AtomicBool::new(false);
static USB_LAST_STATUS: AtomicI32 = AtomicI32::new(IPC_OK);
// Retain the last failed automatic lock LED report separately from close status.
static LAST_LOCK_LED_ERROR: AtomicI32 = AtomicI32::new(IPC_OK);
static KEYBOARD_INITIALIZED: AtomicBool = AtomicBool::new(false);
static HOST_DEVICE_PRESENT: AtomicBool = AtomicBool::new(false);
static LED_BITS: AtomicU8 = AtomicU8::new(0);
static ACTIVE_MODIFIERS: AtomicU16 = AtomicU16::new(0);
static CALLBACK_PRESENT: AtomicBool = AtomicBool::new(false);
const LAYOUT_DE_NODEAD: u8 = 7;
const LAYOUT_US_DVORAK: u8 = 8;
const LAYOUT_US_DVORAK_SWAPCTRLCAPS: u8 = 9;
const LAYOUT_US_SWAPCTRLCAPS: u8 = 10;
const LAYOUT_FR_SWAPCTRLCAPS: u8 = 11;
const LAYOUT_JP_SWAPCTRLCAPS: u8 = 12;
const LAYOUT_DK: u8 = 13;
const LAYOUT_DK_NODEAD: u8 = 14;
const LAYOUT_SV: u8 = 15;
const LAYOUT_SV_NODEAD: u8 = 16;
const LAYOUT_NO: u8 = 17;
const LAYOUT_NO_NODEAD: u8 = 18;
const LAYOUT_UK: u8 = 19;
const LAYOUT_NL_NODEAD: u8 = 20;
const LAYOUT_CF: u8 = 21;
const LAYOUT_CF_NODEAD: u8 = 22;
const LAYOUT_PT: u8 = 23;
const LAYOUT_PT_APPLE: u8 = 24;
const LAYOUT_LA: u8 = 25;
const LAYOUT_SG: u8 = 26;
const LAYOUT_SG_NODEAD: u8 = 27;
const LAYOUT_SF: u8 = 28;
const LAYOUT_SF_NODEAD: u8 = 29;
const LAYOUT_BR: u8 = 30;
const LAYOUT_BE: u8 = 31;
const LAYOUT_BE_SWAPCTRLCAPS: u8 = 32;
const LAYOUT_TR: u8 = 33;
const LAYOUT_TR_NODEAD: u8 = 34;
const LAYOUT_FR_DVORAK: u8 = 35;
const LAYOUT_FR_DVORAK_SWAPCTRLCAPS: u8 = 36;
const LAYOUT_FR_APPLE: u8 = 37;
const LAYOUT_FR_APPLE_SWAPCTRLCAPS: u8 = 38;
const LAYOUT_US_IOPENER: u8 = 39;
const LAYOUT_US_IOPENER_SWAPCTRLCAPS: u8 = 40;
const LAYOUT_LT: u8 = 41;
const LAYOUT_LV: u8 = 42;
const LAYOUT_PL: u8 = 43;
const LAYOUT_SI: u8 = 44;
const LAYOUT_HU: u8 = 45;
const LAYOUT_RU: u8 = 46;
const LAYOUT_UA: u8 = 47;
static KEYBOARD_LAYOUT: AtomicU8 = AtomicU8::new(0);
#[cfg(target_arch = "powerpc")]
static KEYBOARD_LAYOUT_SELECTED: AtomicBool = AtomicBool::new(false);

#[cfg(target_arch = "powerpc")]
const KBD_THREAD_STACK_SIZE: usize = 4 * 1024;
#[cfg(target_arch = "powerpc")]
const KBD_THREAD_PRIORITY: u8 = 64;
#[cfg(target_arch = "powerpc")]
const KBD_POLL_TICKS: u64 = lwp::TICKS_PER_SECOND / 100;
#[cfg(target_arch = "powerpc")]
const KBD_DISCOVERY_INTERVAL_POLLS: u32 = 300;
#[cfg(target_arch = "powerpc")]
const KBD_CONNECT_LED_FLASH_TICKS: u64 = lwp::TICKS_PER_SECOND / 5;
const STDIN_BUFFER_CAPACITY: usize = 255;
#[cfg(target_arch = "powerpc")]
#[repr(align(8))]
struct KeyboardThreadStack([u8; KBD_THREAD_STACK_SIZE]);
#[cfg(target_arch = "powerpc")]
static mut KBD_THREAD_STACK: KeyboardThreadStack = KeyboardThreadStack([0; KBD_THREAD_STACK_SIZE]);
#[cfg(target_arch = "powerpc")]
static mut KBD_THREAD: lwp::LwpThread = lwp::LWP_THREAD_NULL;
#[cfg(target_arch = "powerpc")]
static KBD_THREAD_RUNNING: AtomicBool = AtomicBool::new(false);
#[cfg(target_arch = "powerpc")]
static KBD_THREAD_QUIT: AtomicBool = AtomicBool::new(false);

static mut USB_CALLBACK: EventCallback = None;
static mut KEYBOARD_CALLBACK: KeyPressCallback = None;
#[cfg(target_arch = "powerpc")]
static mut PREVIOUS_STDIN_DEVICE: *const ogc_sysbase::Devoptab = core::ptr::null();
static mut LAST_SCAN: ScanSnapshot = ScanSnapshot {
    modifiers: 0,
    keycodes: [0; MAX_SCAN_KEYS],
};
static mut NEXT_SCAN: ScanSnapshot = ScanSnapshot {
    modifiers: 0,
    keycodes: [0; MAX_SCAN_KEYS],
};
// Accessed only in the same serialized keyboard event path as HELD_SYMBOLS.
#[derive(Clone, Copy)]
enum Compose {
    Idle,
    AwaitFirst,
    AwaitSecond(u16),
}
static mut COMPOSE: Compose = Compose::Idle;
// Internal marker, not a C keysym or an emitted event.
const CONSUMED_COMPOSE_KEY: u16 = u16::MAX;
const HELD_EXPLICIT_VOID: u16 = u16::MAX - 1;
const KS_VOID_SYMBOL: u16 = 0xf500;
static mut HELD_SYMBOLS: [u16; 256] = [0; 256];

#[cfg(target_arch = "powerpc")]
#[derive(Copy, Clone)]
struct UsbKeyboardDevice {
    connected: bool,
    fd: i32,
    sc_ndata: ScanSnapshot,
    sc_odata: ScanSnapshot,
    leds: u8,
    cb: EventCallback,
    configuration: u8,
    interface: u8,
    alt_interface: u8,
    ep: u8,
    ep_size: u16,
}

#[cfg(target_arch = "powerpc")]
impl UsbKeyboardDevice {
    const fn new() -> Self {
        Self {
            connected: false,
            fd: -1,
            sc_ndata: ScanSnapshot {
                modifiers: 0,
                keycodes: [0; MAX_SCAN_KEYS],
            },
            sc_odata: ScanSnapshot {
                modifiers: 0,
                keycodes: [0; MAX_SCAN_KEYS],
            },
            leds: 0,
            cb: None,
            configuration: 0,
            interface: 0,
            alt_interface: 0,
            ep: 0,
            ep_size: 0,
        }
    }
}

#[cfg(target_arch = "powerpc")]
static mut POWERPC_KEYBOARD: UsbKeyboardDevice = UsbKeyboardDevice::new();

#[inline]
const fn keyboard_host_compatibility_enabled() -> bool {
    !cfg!(target_arch = "powerpc")
}

struct LockedQueue<T> {
    locked: AtomicBool,
    queue: UnsafeCell<Option<VecDeque<T>>>,
}

unsafe impl<T: Send> Sync for LockedQueue<T> {}

impl<T> LockedQueue<T> {
    const fn new() -> Self {
        Self {
            locked: AtomicBool::new(false),
            queue: UnsafeCell::new(None),
        }
    }

    fn with_queue<R>(&self, f: impl FnOnce(&mut VecDeque<T>) -> R) -> R {
        while self
            .locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
            #[cfg(target_arch = "powerpc")]
            lwp::yield_thread();
        }
        struct Guard<'a>(&'a AtomicBool);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _guard = Guard(&self.locked);
        let slot = unsafe { &mut *self.queue.get() };
        let queue = slot.get_or_insert_with(VecDeque::new);
        f(queue)
    }
}

// Real USB callback events are queued here for get_event and stdin consumers.
static EVENT_QUEUE: LockedQueue<KeyboardEvent> = LockedQueue::new();
static STDIN_KEY_QUEUE: LockedQueue<u8> = LockedQueue::new();

fn queue_push(event: KeyboardEvent) -> bool {
    EVENT_QUEUE.with_queue(|queue| queue.push_back(event));
    true
}

fn queue_pop() -> Option<KeyboardEvent> {
    EVENT_QUEUE.with_queue(VecDeque::pop_front)
}

fn stdin_key_try_push(key: u8) -> bool {
    STDIN_KEY_QUEUE.with_queue(|queue| {
        if queue.len() >= STDIN_BUFFER_CAPACITY {
            return false;
        }
        queue.push_back(key);
        true
    })
}

fn stdin_key_has_space() -> bool {
    STDIN_KEY_QUEUE.with_queue(|queue| queue.len() < STDIN_BUFFER_CAPACITY)
}

fn stdin_key_pop() -> Option<u8> {
    STDIN_KEY_QUEUE.with_queue(VecDeque::pop_front)
}

fn stdin_key_clear() {
    STDIN_KEY_QUEUE.with_queue(VecDeque::clear);
}

#[cfg(target_arch = "powerpc")]
unsafe extern "C" fn keyboard_stdin_read(
    _reent: *mut ogc_sysbase::Reent,
    _file: *mut c_void,
    output: *mut c_char,
    len: usize,
) -> isize {
    if output.is_null() {
        return -1;
    }
    let mut read = 0;
    while read < len {
        let byte = loop {
            if let Some(byte) = stdin_key_pop() {
                break byte;
            }
            core::hint::spin_loop();
            lwp::yield_thread();
        };
        unsafe { *output.add(read) = byte as c_char };
        read += 1;
        unsafe {
            if let Some(callback) = KEYBOARD_CALLBACK {
                callback(byte as c_char);
            }
        }
    }
    read as isize
}

#[cfg(target_arch = "powerpc")]
static STDIN_DEVICE_NAME: &[u8] = b"stdin\0";

#[cfg(target_arch = "powerpc")]
static mut STDIN_DEVICE: ogc_sysbase::Devoptab = ogc_sysbase::Devoptab {
    name: STDIN_DEVICE_NAME.as_ptr().cast(),
    struct_size: 0,
    open_r: None,
    close_r: None,
    write_r: None,
    read_r: Some(keyboard_stdin_read),
    seek_r: None,
    fstat_r: None,
    stat_r: None,
    link_r: None,
    unlink_r: None,
    chdir_r: None,
    rename_r: None,
    mkdir_r: None,
    dir_state_size: 0,
    diropen_r: None,
    dirreset_r: None,
    dirnext_r: None,
    dirclose_r: None,
    statvfs_r: None,
    ftruncate_r: None,
    fsync_r: None,
    device_data: core::ptr::null_mut(),
    chmod_r: None,
    fchmod_r: None,
    rmdir_r: None,
    lstat_r: None,
    utimes_r: None,
    fpathconf_r: None,
    pathconf_r: None,
    symlink_r: None,
    readlink_r: None,
};

fn queue_flush() -> i32 {
    let mut count = 0;
    while queue_pop().is_some() {
        count += 1;
    }
    count
}

fn modifier_mask_for_keycode(keycode: u8) -> u16 {
    match keycode {
        224 => MOD_CONTROL_L,
        225 => MOD_SHIFT_L,
        226 => MOD_META_L,
        227 => 0,
        228 => MOD_CONTROL_R,
        229 => MOD_SHIFT_R,
        230 | 231
            if symbol_tables::extended(KEYBOARD_LAYOUT.load(Ordering::Acquire), keycode)
                .is_some_and(|symbols| symbols[0] == 0xf10a) =>
        {
            MOD_MODESHIFT
        }
        230 => MOD_META_R,
        231 => 0,
        _ => 0,
    }
}

const US_LAYOUT: &[(u8, u16, u16)] = &[
    (4, b'a' as u16, b'A' as u16),
    (5, b'b' as u16, b'B' as u16),
    (6, b'c' as u16, b'C' as u16),
    (7, b'd' as u16, b'D' as u16),
    (8, b'e' as u16, b'E' as u16),
    (9, b'f' as u16, b'F' as u16),
    (10, b'g' as u16, b'G' as u16),
    (11, b'h' as u16, b'H' as u16),
    (12, b'i' as u16, b'I' as u16),
    (13, b'j' as u16, b'J' as u16),
    (14, b'k' as u16, b'K' as u16),
    (15, b'l' as u16, b'L' as u16),
    (16, b'm' as u16, b'M' as u16),
    (17, b'n' as u16, b'N' as u16),
    (18, b'o' as u16, b'O' as u16),
    (19, b'p' as u16, b'P' as u16),
    (20, b'q' as u16, b'Q' as u16),
    (21, b'r' as u16, b'R' as u16),
    (22, b's' as u16, b'S' as u16),
    (23, b't' as u16, b'T' as u16),
    (24, b'u' as u16, b'U' as u16),
    (25, b'v' as u16, b'V' as u16),
    (26, b'w' as u16, b'W' as u16),
    (27, b'x' as u16, b'X' as u16),
    (28, b'y' as u16, b'Y' as u16),
    (29, b'z' as u16, b'Z' as u16),
    (30, b'1' as u16, b'!' as u16),
    (31, b'2' as u16, b'@' as u16),
    (32, b'3' as u16, b'#' as u16),
    (33, b'4' as u16, b'$' as u16),
    (34, b'5' as u16, b'%' as u16),
    (35, b'6' as u16, b'^' as u16),
    (36, b'7' as u16, b'&' as u16),
    (37, b'8' as u16, b'*' as u16),
    (38, b'9' as u16, b'(' as u16),
    (39, b'0' as u16, b')' as u16),
    (40, 0x000d, 0x000d),
    (41, 0x1b, 0x1b),
    (42, 0x08, 0x08),
    (43, b'\t' as u16, b'\t' as u16),
    (44, b' ' as u16, b' ' as u16),
    (45, b'-' as u16, b'_' as u16),
    (46, b'=' as u16, b'+' as u16),
    (47, b'[' as u16, b'{' as u16),
    (48, b']' as u16, b'}' as u16),
    (49, b'\\' as u16, b'|' as u16),
    (50, b'\\' as u16, b'|' as u16),
    (51, b';' as u16, b':' as u16),
    (52, b'\'' as u16, b'"' as u16),
    (53, b'`' as u16, b'~' as u16),
    (54, b',' as u16, b'<' as u16),
    (55, b'.' as u16, b'>' as u16),
    (56, b'/' as u16, b'?' as u16),
    (70, 0xf3c2, 0xf3c2),
    (72, 0xf3c1, 0xf3c1),
    (73, 0xf389, 0xf389), // Insert
    (74, 0xf381, 0xf381), // Home
    (75, 0xf382, 0xf382), // Page Up
    (76, 0x007f, 0x007f), // Delete
    (77, 0xf388, 0xf388), // End
    (78, 0xf383, 0xf383), // Page Down
    (79, 0xf387, 0xf387), // Right
    (80, 0xf386, 0xf386), // Left
    (81, 0xf385, 0xf385), // Down
    (82, 0xf384, 0xf384), // Up
    (101, 0xf3c0, 0xf3c0),
    (116, 0xf393, 0xf393),
    (117, 0xf38a, 0xf38a),
    (118, 0xf38f, 0xf38f),
    (119, 0xf391, 0xf391),
    (120, KS_VOID_SYMBOL, KS_VOID_SYMBOL), // Stop: command metadata is not an event symbol.
    (121, 0xf38e, 0xf38e),
    (122, 0xf390, 0xf390),
    (123, 0xf395, 0xf395),
    (124, 0xf392, 0xf392),
    (125, 0xf394, 0xf394),
    (126, 0xf38c, 0xf38c),
    (127, 0xf3d1, 0xf3d1),
    (128, 0xf3d3, 0xf3d3),
    (129, 0xf3d2, 0xf3d2),
];

fn function_key_symbol(key_code: u8, modifiers: u16) -> Option<u16> {
    // The pinned C keymaps leave extended function usages 104 through 115 unmapped.
    if (104..=115).contains(&key_code) {
        return Some(KS_VOID_SYMBOL);
    }
    if !(58..=69).contains(&key_code) {
        return None;
    }
    // Pinned wscons extracts the Screen command tag before filling the row.
    // The one real symbol is lower-case F; Shift or Caps selects upper-case F.
    let plain = KS_LOWER_F1 + u16::from(key_code - 58);
    let uppercase = modifiers & (MOD_SHIFT_L | MOD_SHIFT_R | MOD_SHIFTLOCK | MOD_CAPSLOCK) != 0;
    Some(if uppercase { c_upper(plain) } else { plain })
}

fn modifier_lock_key_symbol(key_code: u8, modifiers: u16) -> Option<u16> {
    let shifted = modifiers & (MOD_SHIFT_L | MOD_SHIFT_R | MOD_SHIFTLOCK) != 0;
    Some(match key_code {
        57 => KS_CAPS_LOCK,
        71 => KS_HOLD_SCREEN,
        83 => KS_NUM_LOCK,
        // Pinned wscons strips Cmd1/Cmd2 metadata before selecting these inherited symbols.
        224 => KS_CONTROL_L,
        225 => KS_SHIFT_L,
        226 => KS_ALT_L,
        227 => KS_META_L,
        228 => KS_CONTROL_R,
        229 => KS_SHIFT_R,
        230 => {
            if shifted {
                KS_ALT_R
            } else {
                KS_CMD2
            }
        }
        231 => KS_META_R,
        _ => return None,
    })
}

fn mode_shift(modifiers: u16) -> bool {
    modifiers & (MOD_MODESHIFT | MOD_MODELOCK) != 0
        && modifiers & (MOD_CONTROL_L | MOD_CONTROL_R) == 0
}

fn keypad_symbol(layout: u8, key: u8, modifiers: u16) -> Option<u16> {
    const OPERATORS: [u16; 5] = [0xf22f, 0xf22a, 0xf22d, 0xf22b, 0xf20d];
    const NAVIGATION: [u16; 11] = [
        0xf29c, 0xf299, 0xf29b, 0xf296, 0xf29d, 0xf298, 0xf295, 0xf297, 0xf29a, 0xf29e, 0xf29f,
    ];
    if (84..=88).contains(&key) {
        return Some(OPERATORS[usize::from(key - 84)]);
    }
    let offset = key.checked_sub(89)?;
    let nav = *NAVIGATION.get(usize::from(offset))?;
    let shift = modifiers & (MOD_SHIFT_L | MOD_SHIFT_R | MOD_SHIFTLOCK) != 0;
    if shift ^ (modifiers & MOD_NUMLOCK != 0) {
        Some(match offset {
            0..=8 => 0xf231 + u16::from(offset),
            9 => 0xf230,
            // The keypad decimal key may have an explicit layout row.
            // Its navigation plane and unmapped layouts keep Delete.
            _ => symbol_tables::extended(layout, key).map_or(nav, |groups| groups[1]),
        })
    } else {
        Some(nav)
    }
}

fn c_upper(symbol: u16) -> u16 {
    match symbol {
        KS_LOWER_F1..=KS_LOWER_F20 => symbol + (KS_F1 - KS_LOWER_F1),
        0x61..=0x7a | 0xe0..=0xf6 | 0xf8..=0xfe => symbol - 32,
        _ => symbol,
    }
}

fn is_dead_symbol(symbol: u16) -> bool {
    matches!(
        symbol,
        0x0300 | 0x0301 | 0x0302 | 0x0303 | 0x0308 | 0x030a | 0x0327
    )
}

fn translate_symbol(key_code: u8, modifiers: u16) -> u16 {
    let layout = KEYBOARD_LAYOUT.load(Ordering::Acquire);
    if let Some(symbol) = keypad_symbol(layout, key_code, modifiers) {
        return symbol;
    }
    let shift = (modifiers & (MOD_SHIFT_L | MOD_SHIFT_R | MOD_SHIFTLOCK)) != 0;
    let caps = (modifiers & MOD_CAPSLOCK) != 0;
    if let Some(groups) = symbol_tables::extended(layout, key_code) {
        let group = if mode_shift(modifiers) { 2 } else { 0 };
        return if caps && !shift {
            c_upper(groups[group])
        } else {
            groups[group + usize::from(shift)]
        };
    }
    if let Some(symbol) = modifier_lock_key_symbol(key_code, modifiers) {
        return symbol;
    }
    if let Some(symbol) = function_key_symbol(key_code, modifiers) {
        return symbol;
    }

    // Pinned US-family descriptors leave ISO usage 100 absent; UK maps it.
    let us_family = matches!(
        layout,
        0 | LAYOUT_US_SWAPCTRLCAPS
            | LAYOUT_US_DVORAK
            | LAYOUT_US_DVORAK_SWAPCTRLCAPS
            | LAYOUT_US_IOPENER
            | LAYOUT_US_IOPENER_SWAPCTRLCAPS
    );
    // Pinned English descriptors leave these report usages absent. Emit
    // an explicit Void so the reader receives one NUL, not a filtered event.
    if (key_code == 100 && us_family)
        || (matches!(key_code, 102 | 103 | 130..=223 | 232..=255)
            && (us_family || layout == LAYOUT_UK))
    {
        return KS_VOID_SYMBOL;
    }

    let layout = symbol_tables::base_layout(layout);
    let is_letter = ((4..=29).contains(&key_code) && !(layout == 2 && key_code == 16))
        || (matches!(layout, 2 | 3) && key_code == 51);
    let use_shifted = shift || (caps && is_letter);
    if let Some(symbol) = layout_symbol(layout, key_code, use_shifted) {
        return symbol;
    }
    let key_code = match layout {
        // German keyboards swap Y and Z positions (QWERTZ).
        1 if key_code == 28 => 29,
        1 if key_code == 29 => 28,
        // French keyboards use AZERTY letter positions.
        2 => match key_code {
            20 => 4,  // Q position produces A
            4 => 20,  // A position produces Q
            29 => 26, // Z position produces W
            26 => 29, // W position produces Z
            _ => key_code,
        },
        _ => key_code,
    };
    US_LAYOUT
        .iter()
        .find(|entry| entry.0 == key_code)
        .map(|entry| if use_shifted { entry.2 } else { entry.1 })
        .unwrap_or(0)
}

fn layout_symbol(layout: u8, key: u8, shifted: bool) -> Option<u16> {
    let pair = match (layout, key) {
        // The following pairs copy the printable normal/shifted columns from
        // ukbd_keydesc_*. Unlisted codes use the US base table.
        (1, 31) => (b'2' as u16, b'"' as u16),
        (1, 32) => (b'3' as u16, 0x00a7),
        (1, 35) => (b'6' as u16, b'&' as u16),
        (1, 36) => (b'7' as u16, b'/' as u16),
        (1, 37) => (b'8' as u16, b'(' as u16),
        (1, 38) => (b'9' as u16, b')' as u16),
        (1, 39) => (b'0' as u16, b'=' as u16),
        (1, 45) => (0x00df, b'?' as u16),
        (1, 46) => (0, 0),
        (1, 48) => (b'+' as u16, b'*' as u16),
        (1, 49) => (b'#' as u16, b'\'' as u16),
        (1, 50) => (b'#' as u16, b'\'' as u16),
        (1, 53) => (0, 0),
        (1, 54) => (b',' as u16, b';' as u16),
        (1, 55) => (b'.' as u16, b':' as u16),
        (1, 56) => (b'-' as u16, b'_' as u16),
        (2, 20) => (b'a' as u16, b'A' as u16),
        (2, 4) => (b'q' as u16, b'Q' as u16),
        (2, 29) => (b'w' as u16, b'W' as u16),
        (2, 26) => (b'z' as u16, b'Z' as u16),
        (2, 30) => (b'&' as u16, b'1' as u16),
        (2, 31) => (0x00e9, b'2' as u16),
        (2, 32) => (b'"' as u16, b'3' as u16),
        (2, 33) => (b'\'' as u16, b'4' as u16),
        (2, 34) => (b'(' as u16, b'5' as u16),
        (2, 35) => (b'-' as u16, b'6' as u16),
        (2, 36) => (0x00e8, b'7' as u16),
        (2, 38) => (0x00e7, b'9' as u16),
        (2, 39) => (0x00e0, b'0' as u16),
        (2, 45) => (b')' as u16, 0x00b0),
        (2, 46) => (b'=' as u16, b'+' as u16),
        (2, 47) => (0, 0),
        (2, 48) => (b'$' as u16, 0x00a3),
        (2, 49) => (b'*' as u16, 0x00b5),
        (2, 50) => (b'*' as u16, 0x00b5),
        (2, 16) => (b',' as u16, b'?' as u16),
        (2, 51) => (b'm' as u16, b'M' as u16),
        (2, 52) => (0x00f9, b'%' as u16),
        (2, 53) => (0x00b2, 0x00b2),
        (2, 54) => (b';' as u16, b'.' as u16),
        (2, 55) => (b':' as u16, b'/' as u16),
        (2, 56) => (b'!' as u16, 0x00a7),
        (3, 30) => (b'1' as u16, b'!' as u16),
        (3, 31) => (b'2' as u16, b'"' as u16),
        (3, 32) => (b'3' as u16, 0x00b7),
        (3, 33) => (b'4' as u16, b'$' as u16),
        (3, 35) => (b'6' as u16, b'&' as u16),
        (3, 36) => (b'7' as u16, b'/' as u16),
        (3, 37) => (b'8' as u16, b'(' as u16),
        (3, 38) => (b'9' as u16, b')' as u16),
        (3, 39) => (b'0' as u16, b'=' as u16),
        (3, 45) => (b'\'' as u16, b'?' as u16),
        (3, 46) => (0x00a1, 0x00bf),
        (3, 47) => (0, 0),
        (3, 48) => (b'+' as u16, b'*' as u16),
        (3, 49) => (0x00e7, 0x00c7),
        (3, 50) => (0x00e7, 0x00c7),
        (3, 51) => (0x00f1, 0x00d1),
        (3, 52) => (0, 0),
        (3, 53) => (0x00b0, 0x00aa),
        (3, 54) => (b',' as u16, b';' as u16),
        (3, 55) => (b'.' as u16, b':' as u16),
        (3, 56) => (b'-' as u16, b'_' as u16),
        (4, 31) => (b'2' as u16, b'"' as u16),
        (4, 32) => (b'3' as u16, 0x00a3),
        (4, 34) => (b'5' as u16, b'%' as u16),
        (4, 35) => (b'6' as u16, b'&' as u16),
        (4, 36) => (b'7' as u16, b'/' as u16),
        (4, 37) => (b'8' as u16, b'(' as u16),
        (4, 38) => (b'9' as u16, b')' as u16),
        (4, 39) => (b'0' as u16, b'=' as u16),
        (4, 45) => (b'\'' as u16, b'?' as u16),
        (4, 47) => (0x00e8, 0x00e9),
        (4, 48) => (b'+' as u16, b'*' as u16),
        (4, 51) => (0x00f2, 0x00c7),
        (4, 52) => (0x00e0, 0x00b0),
        (4, 53) => (b'\\' as u16, b'|' as u16),
        (4, 54) => (b',' as u16, b';' as u16),
        (4, 55) => (b'.' as u16, b':' as u16),
        (4, 56) => (b'-' as u16, b'_' as u16),
        (5, 30) => (b'1' as u16, b'!' as u16),
        (5, 31) => (b'2' as u16, b'"' as u16),
        (5, 32) => (b'3' as u16, b'#' as u16),
        (5, 33) => (b'4' as u16, b'$' as u16),
        (5, 34) => (b'5' as u16, b'%' as u16),
        (5, 35) => (b'6' as u16, b'&' as u16),
        (5, 36) => (b'7' as u16, b'_' as u16),
        (5, 37) => (b'8' as u16, b'(' as u16),
        (5, 38) => (b'9' as u16, b')' as u16),
        (5, 39) => (b'0' as u16, b'\'' as u16),
        (5, 45) => (b'/' as u16, b'?' as u16),
        (5, 46) => (0x00b0, 0),
        (5, 47) => (0, 0),
        (5, 48) => (b'*' as u16, b'|' as u16),
        (5, 49) => (b'<' as u16, b'>' as u16),
        (5, 50) => (b'<' as u16, b'>' as u16),
        (5, 51) => (b'+' as u16, 0x00b1),
        (5, 52) => (0, 0),
        (5, 53) => (b'@' as u16, 0x00a7),
        (5, 54) => (b',' as u16, b';' as u16),
        (5, 55) => (b'.' as u16, b':' as u16),
        (5, 56) => (b'-' as u16, b'=' as u16),
        (6, 31) => (b'2' as u16, b'"' as u16),
        (6, 35) => (b'6' as u16, b'&' as u16),
        (6, 36) => (b'7' as u16, b'\'' as u16),
        (6, 37) => (b'8' as u16, b'(' as u16),
        (6, 38) => (b'9' as u16, b')' as u16),
        (6, 39) => (b'0' as u16, b'0' as u16),
        (6, 45) => (b'-' as u16, b'=' as u16),
        (6, 46) => (b'^' as u16, b'~' as u16),
        (6, 47) => (b'@' as u16, b'`' as u16),
        (6, 48) => (b'[' as u16, b'{' as u16),
        (6, 49) | (6, 50) => (b']' as u16, b'}' as u16),
        (6, 51) => (b';' as u16, b'+' as u16),
        (6, 52) => (b':' as u16, b'*' as u16),
        // Preserve the pinned Japanese event symbols, not IME actions.
        (6, 53) => (0xf112, 0xf112),
        (6, 135) => (0xf113, 0xf113),
        (6, 136) => (0x005c, b'_' as u16),
        (6, 137) => (0xf115, 0xf115),
        (6, 138) => (0xf116, 0xf116),
        (6, 139) => (0x005c, b'|' as u16),
        _ => return None,
    };
    Some(if shifted { pair.1 } else { pair.0 })
}

fn layout_from_name(name: &[u8]) -> Option<u8> {
    match name {
        b"us" => Some(0),
        b"us-swapctrlcaps" => Some(LAYOUT_US_SWAPCTRLCAPS),
        b"us-dvorak" => Some(LAYOUT_US_DVORAK),
        b"us-swapctrlcaps-dvorak" => Some(LAYOUT_US_DVORAK_SWAPCTRLCAPS),
        b"us-iopener" => Some(LAYOUT_US_IOPENER),
        b"us-swapctrlcaps-iopener" => Some(LAYOUT_US_IOPENER_SWAPCTRLCAPS),
        b"de" | b"de-de" => Some(1),
        b"de-nodead" | b"de-de-nodead" => Some(LAYOUT_DE_NODEAD),
        b"fr" | b"fr-fr" | b"fr-azerty" => Some(2),
        b"fr-swapctrlcaps" => Some(LAYOUT_FR_SWAPCTRLCAPS),
        b"fr-dvorak" => Some(LAYOUT_FR_DVORAK),
        b"fr-swapctrlcaps-dvorak" => Some(LAYOUT_FR_DVORAK_SWAPCTRLCAPS),
        b"fr-apple" => Some(LAYOUT_FR_APPLE),
        b"fr-swapctrlcaps-apple" => Some(LAYOUT_FR_APPLE_SWAPCTRLCAPS),
        b"es" | b"es-es" => Some(3),
        b"it" | b"it-it" => Some(4),
        b"nl" | b"nl-nl" => Some(5),
        b"nl-nodead" => Some(LAYOUT_NL_NODEAD),
        b"jp" | b"jp-jp" => Some(6),
        b"jp-swapctrlcaps" => Some(LAYOUT_JP_SWAPCTRLCAPS),
        b"dk" => Some(LAYOUT_DK),
        b"dk-nodead" => Some(LAYOUT_DK_NODEAD),
        b"sv" => Some(LAYOUT_SV),
        b"sv-nodead" => Some(LAYOUT_SV_NODEAD),
        b"no" => Some(LAYOUT_NO),
        b"no-nodead" => Some(LAYOUT_NO_NODEAD),
        b"uk" => Some(LAYOUT_UK),
        b"cf" => Some(LAYOUT_CF),
        b"cf-nodead" => Some(LAYOUT_CF_NODEAD),
        b"pt" => Some(LAYOUT_PT),
        b"pt-apple" => Some(LAYOUT_PT_APPLE),
        b"la" => Some(LAYOUT_LA),
        b"sg" => Some(LAYOUT_SG),
        b"sg-nodead" => Some(LAYOUT_SG_NODEAD),
        b"sf" => Some(LAYOUT_SF),
        b"sf-nodead" => Some(LAYOUT_SF_NODEAD),
        b"br" => Some(LAYOUT_BR),
        b"be" => Some(LAYOUT_BE),
        b"be-swapctrlcaps" => Some(LAYOUT_BE_SWAPCTRLCAPS),
        b"tr" => Some(LAYOUT_TR),
        b"tr-nodead" => Some(LAYOUT_TR_NODEAD),
        b"lt" => Some(LAYOUT_LT),
        b"lv" => Some(LAYOUT_LV),
        b"pl" => Some(LAYOUT_PL),
        b"si" => Some(LAYOUT_SI),
        b"hu" => Some(LAYOUT_HU),
        b"ru" => Some(LAYOUT_RU),
        b"ua" => Some(LAYOUT_UA),
        _ => None,
    }
}

fn layout_from_map_contents(contents: &[u8]) -> Option<u8> {
    if contents.is_empty() || contents.len() >= 64 {
        return None;
    }
    let end = contents
        .iter()
        .position(|byte| !byte.is_ascii_alphabetic() && *byte != b'-')
        .unwrap_or(contents.len());
    layout_from_name(&contents[..end])
}

fn layout_from_console_language(language: i32) -> u8 {
    match language {
        x if x == ogc_conf::CONF_LANG_GERMAN as i32 => 1,
        x if x == ogc_conf::CONF_LANG_FRENCH as i32 => 2,
        x if x == ogc_conf::CONF_LANG_SPANISH as i32 => 3,
        x if x == ogc_conf::CONF_LANG_ITALIAN as i32 => 4,
        x if x == ogc_conf::CONF_LANG_DUTCH as i32 => 5,
        x if x == ogc_conf::CONF_LANG_JAPANESE as i32 => 6,
        _ => 0,
    }
}

#[cfg(target_arch = "powerpc")]
fn select_keyboard_layout(language: impl FnOnce() -> i32) {
    if KEYBOARD_LAYOUT_SELECTED.load(Ordering::Acquire) {
        return;
    }

    let path = c"/wiikbd.map";
    let layout = ogc_sysbase::DeviceFile::open_read(path)
        .and_then(|file| {
            let mut name = [0u8; 64];
            let size = usize::try_from(file.metadata().ok()?.st_size).ok()?;
            if !(1..name.len()).contains(&size) {
                return None;
            }
            let data = &mut name[..size];
            let count = file.read(data).ok()?;
            if count != size {
                return None;
            }
            layout_from_map_contents(data)
        })
        .unwrap_or_else(|| layout_from_console_language(language()));
    KEYBOARD_LAYOUT.store(layout, Ordering::Release);
    // Like libogc's loaded layout identifier, keep the choice across deinit.
    KEYBOARD_LAYOUT_SELECTED.store(true, Ordering::Release);
}

fn lock_modifier_for_keycode(keycode: u8) -> Option<(u16, i32)> {
    match keycode {
        57 => Some((MOD_CAPSLOCK, USBKEYBOARD_LEDCAPS)),
        71 => Some((MOD_HOLDSCREEN, USBKEYBOARD_LEDSCROLL)),
        83 => Some((MOD_NUMLOCK, USBKEYBOARD_LEDNUM)),
        _ => None,
    }
}

fn lock_modifier_report(modifiers: u16, keycode: u8, pressed: bool) -> Option<(u16, i32, bool)> {
    let (mask, led) = lock_modifier_for_keycode(keycode)?;
    let modifiers = if pressed { modifiers ^ mask } else { modifiers };
    Some((modifiers, led, modifiers & mask != 0))
}

fn submit_usb_event(type_: i32, key_code: u8) {
    dispatch_usb_event(type_, key_code, set_led);
}

fn dispatch_usb_event(type_: i32, key_code: u8, mut report_led: impl FnMut(i32, bool) -> i32) {
    let event = UsbKeyboardEvent { type_, key_code };
    if CALLBACK_PRESENT.load(Ordering::Acquire) {
        unsafe {
            if let Some(cb) = USB_CALLBACK {
                cb(event);
            }
        }
    }

    if !KEYBOARD_INITIALIZED.load(Ordering::Acquire) {
        return;
    }

    let mut modifiers = ACTIVE_MODIFIERS.load(Ordering::Acquire);
    let layout = KEYBOARD_LAYOUT.load(Ordering::Acquire);
    let modifier_key = symbol_tables::modifier_keycode(layout, key_code);
    let mod_mask = modifier_mask_for_keycode(modifier_key);
    let keyboard_type = match type_ {
        USBKEYBOARD_PRESSED => KEYBOARD_PRESSED,
        USBKEYBOARD_RELEASED => KEYBOARD_RELEASED,
        USBKEYBOARD_DISCONNECTED => KEYBOARD_DISCONNECTED,
        _ => return,
    };
    let symbol = unsafe {
        if keyboard_type == KEYBOARD_DISCONNECTED {
            ACTIVE_MODIFIERS.store(0, Ordering::Release);
            HELD_SYMBOLS = [0; 256];
            COMPOSE = Compose::Idle;
            modifiers = 0;
            0
        } else {
            if mod_mask != 0 {
                match keyboard_type {
                    KEYBOARD_PRESSED => modifiers |= mod_mask,
                    KEYBOARD_RELEASED => modifiers &= !mod_mask,
                    _ => {}
                }
                ACTIVE_MODIFIERS.store(modifiers, Ordering::Release);
            }
            let pressed = keyboard_type == KEYBOARD_PRESSED;
            if let Some((next_modifiers, led, led_on)) =
                lock_modifier_report(modifiers, modifier_key, pressed)
            {
                // Update the lock state on press. Report it before both events.
                if pressed {
                    modifiers = next_modifiers;
                    ACTIVE_MODIFIERS.store(modifiers, Ordering::Release);
                }
                let result = report_led(led, led_on);
                if result < 0 {
                    LAST_LOCK_LED_ERROR.store(result, Ordering::Release);
                }
            }

            match keyboard_type {
                KEYBOARD_RELEASED => {
                    let symbol = HELD_SYMBOLS[key_code as usize];
                    HELD_SYMBOLS[key_code as usize] = 0;
                    if symbol == CONSUMED_COMPOSE_KEY {
                        return;
                    }
                    let apple_mode = mode_shift(modifiers)
                        && matches!(layout, LAYOUT_FR_APPLE | LAYOUT_FR_APPLE_SWAPCTRLCAPS);
                    if symbol == HELD_EXPLICIT_VOID || symbol == 0 || apple_mode {
                        let current = translate_symbol(key_code, modifiers);
                        if symbol == 0 && is_dead_symbol(current) {
                            return;
                        }
                        // Explicit Void is not a cached printable press in wscons.
                        // The old slot is consumed even when the new plane is Void.
                        if symbol == HELD_EXPLICIT_VOID || current == KS_VOID_SYMBOL {
                            current
                        } else {
                            symbol
                        }
                    } else {
                        symbol
                    }
                }
                KEYBOARD_PRESSED => {
                    let mut symbol = translate_symbol(key_code, modifiers);
                    let mut explicit_void = symbol == KS_VOID_SYMBOL;
                    if symbol == 0xf109 {
                        COMPOSE = Compose::AwaitFirst;
                        HELD_SYMBOLS[key_code as usize] = CONSUMED_COMPOSE_KEY;
                        ACTIVE_MODIFIERS.store(modifiers | MOD_COMPOSE, Ordering::Release);
                        return;
                    }
                    match COMPOSE {
                        Compose::AwaitFirst => {
                            let shifted =
                                modifiers & (MOD_SHIFT_L | MOD_SHIFT_R | MOD_SHIFTLOCK) != 0;
                            let column = usize::from(shifted);
                            let layout = KEYBOARD_LAYOUT.load(Ordering::Acquire);
                            let altgr_symbol = mode_shift(modifiers)
                                && symbol_tables::extended(layout, key_code)
                                    .is_some_and(|groups| groups[column] != groups[2 + column]);
                            if !altgr_symbol {
                                COMPOSE = Compose::AwaitSecond(symbol);
                                HELD_SYMBOLS[key_code as usize] = CONSUMED_COMPOSE_KEY;
                                return;
                            }
                            COMPOSE = Compose::Idle;
                            modifiers &= !MOD_COMPOSE;
                        }
                        Compose::AwaitSecond(first) => {
                            explicit_void = false;
                            COMPOSE = Compose::Idle;
                            modifiers &= !MOD_COMPOSE;
                            symbol = symbol_tables::compose(first, symbol);
                        }
                        Compose::Idle if is_dead_symbol(symbol) => {
                            COMPOSE = Compose::AwaitSecond(symbol);
                            HELD_SYMBOLS[key_code as usize] = CONSUMED_COMPOSE_KEY;
                            ACTIVE_MODIFIERS.store(modifiers | MOD_COMPOSE, Ordering::Release);
                            return;
                        }
                        Compose::Idle => {}
                    }
                    ACTIVE_MODIFIERS.store(modifiers, Ordering::Release);
                    if symbol != 0 {
                        // A failed Compose also emits Void, but is not an
                        // explicit map cell and keeps its existing release.
                        HELD_SYMBOLS[key_code as usize] =
                            if explicit_void && symbol == KS_VOID_SYMBOL {
                                HELD_EXPLICIT_VOID
                            } else {
                                symbol
                            };
                    }
                    symbol
                }
                _ => 0,
            }
        }
    };
    let _ = queue_push(KeyboardEvent {
        type_: keyboard_type,
        modifiers,
        keycode: key_code,
        symbol,
    });
}

#[cfg(target_arch = "powerpc")]
fn pump_stdin_event() {
    let callback = unsafe { core::ptr::addr_of!(KEYBOARD_CALLBACK).read() };
    if callback.is_none() || !stdin_key_has_space() {
        return;
    }
    let Some(event) = queue_pop() else {
        return;
    };
    if event.type_ == KEYBOARD_PRESSED && event.symbol != 0 {
        let _ = stdin_key_try_push(event.symbol as u8);
    }
}

fn push_connected_event() {
    if KEYBOARD_INITIALIZED.load(Ordering::Acquire) {
        let _ = queue_push(KeyboardEvent {
            type_: KEYBOARD_CONNECTED,
            modifiers: 0,
            keycode: 0,
            symbol: 0,
        });
    }
}

fn set_led_bit(led: i32, on: bool) -> i32 {
    if !USB_CONNECTED.load(Ordering::Acquire) {
        return -1;
    }
    if !(USBKEYBOARD_LEDNUM..=USBKEYBOARD_LEDSCROLL).contains(&led) {
        return -1;
    }
    let mask = 1u8 << led;
    let mut leds = LED_BITS.load(Ordering::Acquire);
    if on {
        leds |= mask;
    } else {
        leds &= !mask;
    }
    LED_BITS.store(leds, Ordering::Release);
    1
}

fn reset_scan_state() {
    unsafe {
        LAST_SCAN = ScanSnapshot::default();
        NEXT_SCAN = ScanSnapshot::default();
        HELD_SYMBOLS = [0; 256];
        COMPOSE = Compose::Idle;
    }
    ACTIVE_MODIFIERS.store(0, Ordering::Release);
}

#[cfg(target_arch = "powerpc")]
unsafe fn powerpc_keyboard() -> &'static mut UsbKeyboardDevice {
    unsafe { &mut *core::ptr::addr_of_mut!(POWERPC_KEYBOARD) }
}

#[cfg(target_arch = "powerpc")]
fn powerpc_reset_scan_state() {
    unsafe {
        POWERPC_KEYBOARD.sc_ndata = ScanSnapshot::default();
        POWERPC_KEYBOARD.sc_odata = ScanSnapshot::default();
    }
    reset_scan_state();
}

#[cfg(target_arch = "powerpc")]
#[derive(Clone, Copy)]
enum LedChange {
    Replace(u8),
    Set { mask: u8, on: bool },
    Toggle(u8),
}

#[cfg(target_arch = "powerpc")]
struct LedReport {
    fd: i32,
    interface: u8,
    bits: u8,
}

#[cfg(target_arch = "powerpc")]
fn prepare_led_report(kbd: &mut UsbKeyboardDevice, change: LedChange) -> Option<LedReport> {
    if !kbd.connected || kbd.fd < 0 {
        return None;
    }
    let bits = match change {
        LedChange::Replace(bits) => bits,
        LedChange::Set { mask, on: true } => kbd.leds | mask,
        LedChange::Set { mask, on: false } => kbd.leds & !mask,
        LedChange::Toggle(mask) => kbd.leds ^ mask,
    };
    // C tracks the desired bits, not the last acknowledged report. Keep the
    // requested state even if the following USB operation returns an error.
    kbd.leds = bits;
    Some(LedReport {
        fd: kbd.fd,
        interface: kbd.interface,
        bits,
    })
}

#[cfg(target_arch = "powerpc")]
fn send_led_report(
    request: Option<LedReport>,
    submit: impl FnOnce(i32, u8, &mut UsbKeyboardByte) -> i32,
) -> i32 {
    let Some(request) = request else { return -1 };
    let mut report = UsbKeyboardByte([request.bits]);
    if submit(request.fd, request.interface, &mut report) < 0 {
        -2
    } else {
        1
    }
}

#[cfg(target_arch = "powerpc")]
fn powerpc_set_leds(change: LedChange) -> i32 {
    let request = unsafe { prepare_led_report(powerpc_keyboard(), change) };
    send_led_report(request, |fd, interface, report| unsafe {
        usb::write_ctrl_msg(
            fd,
            usb::USB_REQTYPE_INTERFACE_SET,
            usb::USB_REQ_SETREPORT,
            (usb::USB_REPTYPE_OUTPUT as u16) << 8,
            interface as u16,
            1,
            report.0.as_mut_ptr().cast::<c_void>(),
        )
    })
}

#[cfg(target_arch = "powerpc")]
unsafe extern "C" fn powerpc_disconnect_callback(_result: i32, _userdata: *mut c_void) -> i32 {
    unsafe {
        let kbd = powerpc_keyboard();
        kbd.connected = false;
        USB_CONNECTED.store(false, Ordering::Release);
        // The USB-layer callback exists independently of KEYBOARD_Init in C.
        // submit_usb_event invokes that callback before applying the high-level
        // keyboard initialization gate.
        submit_usb_event(USBKEYBOARD_DISCONNECTED, 0);
        IPC_OK
    }
}

#[cfg(target_arch = "powerpc")]
fn keyboard_list_for_open(result: usb::Result<usize>) -> core::result::Result<usize, i32> {
    result.map_err(|provider_error| {
        let status = provider_error.raw();
        // The raw keyboard open API maps a failed HID enumeration to -2.
        // Keep nonnegative legacy provider behavior separate from this mapping.
        if status < 0 { -2 } else { status }
    })
}

#[cfg(target_arch = "powerpc")]
fn powerpc_find_keyboard() -> i32 {
    let mut entries = [usb::UsbDeviceEntry::default(); 8];
    let count = match keyboard_list_for_open(usb::device_list(&mut entries, usb::USB_CLASS_HID)) {
        Ok(count) => count,
        Err(open_status) => return open_status,
    };

    for entry in entries.iter().take(count) {
        if entry.vid == 0 || entry.pid == 0 {
            continue;
        }

        let fd = match usb::open_device_handle(entry.device_id, entry.vid, entry.pid) {
            Ok(fd) => fd,
            Err(_) => continue,
        };

        let mut desc = match usb::descriptors(fd) {
            Ok(desc) => desc,
            Err(_) => {
                let mut fd = fd;
                let _ = usb::close_device_handle(&mut fd);
                continue;
            }
        };

        let mut found = None;
        for i_conf in 0..desc.b_num_configurations as usize {
            unsafe {
                let cfg = &*desc.configurations.add(i_conf);
                for i_iface in 0..cfg.b_num_interfaces as usize {
                    let iface = &*cfg.interfaces.add(i_iface);
                    if iface.b_interface_class != usb::USB_CLASS_HID
                        || iface.b_interface_sub_class != usb::USB_SUBCLASS_BOOT
                        || iface.b_interface_protocol != usb::USB_PROTOCOL_KEYBOARD
                    {
                        continue;
                    }

                    for i_ep in 0..iface.b_num_endpoints as usize {
                        let ep = &*iface.endpoints.add(i_ep);
                        if ep.bm_attributes != usb::USB_ENDPOINT_INTERRUPT {
                            continue;
                        }
                        if ep.b_endpoint_address & usb::USB_ENDPOINT_IN == 0 {
                            continue;
                        }
                        found = Some((
                            cfg.b_configuration_value,
                            iface.b_interface_number,
                            iface.b_alternate_setting,
                            ep.b_endpoint_address,
                            ep.w_max_packet_size,
                        ));
                        break;
                    }

                    if found.is_some() {
                        break;
                    }
                }
            }

            if found.is_some() {
                break;
            }
        }

        unsafe { usb::free_descriptors(core::ptr::addr_of_mut!(desc)) };

        let Some((configuration, interface, alt_interface, ep, ep_size)) = found else {
            let mut fd = fd;
            let _ = usb::close_device_handle(&mut fd);
            continue;
        };

        let current_configuration = match usb::configuration(fd) {
            Ok(configuration) => configuration,
            Err(_) => {
                let mut fd = fd;
                let _ = usb::close_device_handle(&mut fd);
                continue;
            }
        };
        if current_configuration != configuration && usb::set_configuration(fd, configuration) < 0 {
            let mut fd = fd;
            let _ = usb::close_device_handle(&mut fd);
            continue;
        }

        if alt_interface != 0 && usb::set_alternative_interface(fd, interface, alt_interface) < 0 {
            let mut fd = fd;
            let _ = usb::close_device_handle(&mut fd);
            continue;
        }

        let mut protocol = UsbKeyboardByte([0]);
        if unsafe {
            usb::read_ctrl_msg(
                fd,
                usb::USB_REQTYPE_INTERFACE_GET,
                usb::USB_REQ_GETPROTOCOL,
                0,
                interface as u16,
                1,
                protocol.0.as_mut_ptr().cast::<c_void>(),
            )
        } < 0
        {
            let mut fd = fd;
            let _ = usb::close_device_handle(&mut fd);
            continue;
        }

        if protocol.0[0] != 0
            && unsafe {
                usb::write_ctrl_msg(
                    fd,
                    usb::USB_REQTYPE_INTERFACE_SET,
                    usb::USB_REQ_SETPROTOCOL,
                    0,
                    interface as u16,
                    0,
                    null_mut(),
                )
            } < 0
        {
            let mut fd = fd;
            let _ = usb::close_device_handle(&mut fd);
            continue;
        }

        if protocol.0[0] != 0 {
            protocol.0[0] = 0xff;
            if unsafe {
                usb::read_ctrl_msg(
                    fd,
                    usb::USB_REQTYPE_INTERFACE_GET,
                    usb::USB_REQ_GETPROTOCOL,
                    0,
                    interface as u16,
                    1,
                    protocol.0.as_mut_ptr().cast::<c_void>(),
                )
            } < 0
                || protocol.0[0] != 0
            {
                let mut fd = fd;
                let _ = usb::close_device_handle(&mut fd);
                continue;
            }
        }

        if unsafe {
            usb::device_removal_notify_async(fd, Some(powerpc_disconnect_callback), null_mut())
        } < 0
        {
            let mut fd = fd;
            let _ = usb::close_device_handle(&mut fd);
            continue;
        }

        unsafe {
            let kbd = powerpc_keyboard();
            kbd.connected = true;
            kbd.fd = fd;
            kbd.cb = None;
            kbd.configuration = configuration;
            kbd.interface = interface;
            kbd.alt_interface = alt_interface;
            kbd.ep = ep;
            kbd.ep_size = ep_size;
            kbd.leds = 0;
            kbd.sc_ndata = ScanSnapshot::default();
            kbd.sc_odata = ScanSnapshot::default();
        }

        USB_CONNECTED.store(true, Ordering::Release);
        LED_BITS.store(0, Ordering::Release);
        reset_scan_state();
        // Match libwiikeyboard: flash all lock LEDs for 200 ms before
        // publishing the connected event. LED transport errors are ignored.
        let _ = powerpc_set_leds(LedChange::Replace(0b111));
        LED_BITS.store(0b111, Ordering::Release);
        lwp::sleep_ticks(KBD_CONNECT_LED_FLASH_TICKS.max(1));
        let _ = powerpc_set_leds(LedChange::Replace(0));
        LED_BITS.store(0, Ordering::Release);
        push_connected_event();
        return 1;
    }

    -3
}

pub fn initialize() -> i32 {
    if cfg!(target_arch = "powerpc") {
        if USB_INITIALIZED.load(Ordering::Acquire) {
            return 0;
        }
        let rc = usb::initialize();
        if rc == usb::USB_OK {
            USB_INITIALIZED.store(true, Ordering::Release);
        }
        return rc;
    }
    if !keyboard_host_compatibility_enabled() {
        return -1;
    }
    USB_INITIALIZED.store(true, Ordering::Release);
    IPC_OK
}

pub fn deinitialize() -> i32 {
    if cfg!(target_arch = "powerpc") {
        let close_result = try_close();
        if close_result < 0 {
            return close_result;
        }
        let result = usb::deinitialize();
        if result == usb::USB_OK {
            USB_INITIALIZED.store(false, Ordering::Release);
        }
        return result;
    }
    if !keyboard_host_compatibility_enabled() {
        return -1;
    }
    USB_CONNECTED.store(false, Ordering::Release);
    USB_INITIALIZED.store(false, Ordering::Release);
    CALLBACK_PRESENT.store(false, Ordering::Release);
    LED_BITS.store(0, Ordering::Release);
    reset_scan_state();
    IPC_OK
}

/// # Safety
///
/// `cb` must remain valid for any subsequent host-compat scan events while the
/// device is open.
pub unsafe fn open(cb: EventCallback) -> i32 {
    if cfg!(target_arch = "powerpc") {
        if !USB_INITIALIZED.load(Ordering::Acquire) {
            return -1;
        }
        let close_result = try_close();
        if close_result < 0 {
            return close_result;
        }
        unsafe {
            USB_CALLBACK = cb;
        }
        CALLBACK_PRESENT.store(cb.is_some(), Ordering::Release);
        let rc = powerpc_find_keyboard();
        if rc != 1 {
            CALLBACK_PRESENT.store(false, Ordering::Release);
            unsafe {
                USB_CALLBACK = None;
            }
        }
        return rc;
    }
    if !keyboard_host_compatibility_enabled() {
        return -1;
    }
    if !USB_INITIALIZED.load(Ordering::Acquire) {
        return -1;
    }
    if !HOST_DEVICE_PRESENT.load(Ordering::Acquire) {
        return -3;
    }
    unsafe {
        USB_CALLBACK = cb;
    }
    CALLBACK_PRESENT.store(cb.is_some(), Ordering::Release);
    USB_CONNECTED.store(true, Ordering::Release);
    LED_BITS.store(0, Ordering::Release);
    reset_scan_state();
    push_connected_event();
    1
}

fn clear_connection_state() {
    CALLBACK_PRESENT.store(false, Ordering::Release);
    unsafe {
        USB_CALLBACK = None;
    }
    USB_CONNECTED.store(false, Ordering::Release);
    LED_BITS.store(0, Ordering::Release);
}

#[cfg(target_arch = "powerpc")]
fn close_powerpc_keyboard_with(
    kbd: &mut UsbKeyboardDevice,
    clear_halt: impl FnOnce(i32, u8) -> i32,
    close_device: impl FnOnce(&mut i32) -> i32,
) -> i32 {
    let (halt_result, close_result) = if kbd.fd != -1 {
        let halt_result = clear_halt(kbd.fd, kbd.ep);
        let close_result = close_device(&mut kbd.fd);
        (halt_result, close_result)
    } else {
        (usb::USB_OK, usb::USB_OK)
    };

    // Clear all keyboard state even when transport close fails. Keep `fd` as
    // returned by the backend so the caller can retry closing the resource.
    kbd.connected = false;
    kbd.cb = None;
    kbd.leds = 0;
    clear_connection_state();
    powerpc_reset_scan_state();

    if close_result < 0 {
        close_result
    } else {
        halt_result
    }
}

pub fn try_close() -> i32 {
    if cfg!(target_arch = "powerpc") {
        return unsafe {
            close_powerpc_keyboard_with(powerpc_keyboard(), usb::clear_halt, |fd| {
                match usb::close_device_handle(fd) {
                    Ok(()) => usb::USB_OK,
                    Err(error) => error.raw(),
                }
            })
        };
    }
    if !keyboard_host_compatibility_enabled() {
        return -1;
    }
    if USB_CONNECTED.swap(false, Ordering::AcqRel) {
        submit_usb_event(USBKEYBOARD_DISCONNECTED, 0);
    }
    clear_connection_state();
    reset_scan_state();
    IPC_OK
}

pub fn close() {
    let result = try_close();
    USB_LAST_STATUS.store(result, Ordering::Release);
}

pub fn last_status() -> i32 {
    USB_LAST_STATUS.load(Ordering::Acquire)
}

pub fn is_connected() -> bool {
    if cfg!(target_arch = "powerpc") {
        return unsafe { POWERPC_KEYBOARD.connected };
    }
    if !keyboard_host_compatibility_enabled() {
        return false;
    }
    USB_CONNECTED.load(Ordering::Acquire)
}

// Returns false for rollover; the caller must keep the previous report.
fn emit_scan_transitions(
    previous: ScanSnapshot,
    next: ScanSnapshot,
    mut emit: impl FnMut(i32, u8),
) -> bool {
    if next.keycodes[0] == KEY_ERROR {
        return false;
    }

    let changed = previous.modifiers ^ next.modifiers;
    for bit in 0..8u8 {
        let mask = 1u16 << bit;
        if changed & mask != 0 {
            let event = if next.modifiers & mask != 0 {
                USBKEYBOARD_PRESSED
            } else {
                USBKEYBOARD_RELEASED
            };
            emit(event, 224 + bit);
        }
    }

    // libogc pairs the release and press from each scan-report slot.
    for (old, new) in previous.keycodes.into_iter().zip(next.keycodes) {
        if old > 3 && !next.keycodes.contains(&old) {
            emit(USBKEYBOARD_RELEASED, old);
        }
        if new > 3 && !previous.keycodes.contains(&new) {
            emit(USBKEYBOARD_PRESSED, new);
        }
    }

    true
}

pub fn scan() -> i32 {
    if cfg!(target_arch = "powerpc") {
        let (previous, next) = unsafe {
            let kbd = powerpc_keyboard();
            if !kbd.connected || kbd.fd < 0 {
                return -1;
            }

            let mut buffer = UsbKeyboardReport([0u8; 8]);
            let rc = usb::read_intr_msg(
                kbd.fd,
                kbd.ep,
                buffer.0.len().min(u16::MAX as usize) as u16,
                buffer.0.as_mut_ptr().cast::<c_void>(),
            );
            if rc < 0 {
                return -2;
            }

            kbd.sc_ndata.modifiers = u16::from(buffer.0[0]);
            kbd.sc_ndata.keycodes.copy_from_slice(&buffer.0[2..8]);
            (kbd.sc_odata, kbd.sc_ndata)
        };

        // Dispatch may call back into keyboard state (e.g. lock LEDs).
        if emit_scan_transitions(previous, next, submit_usb_event) {
            unsafe { powerpc_keyboard().sc_odata = next };
        }
        return 0;
    }
    if !keyboard_host_compatibility_enabled() {
        return -1;
    }
    if !USB_CONNECTED.load(Ordering::Acquire) {
        return -1;
    }
    let previous = unsafe { LAST_SCAN };
    let next = unsafe { NEXT_SCAN };
    if emit_scan_transitions(previous, next, submit_usb_event) {
        unsafe { LAST_SCAN = next };
    }
    0
}

pub fn set_led(led: i32, on: bool) -> i32 {
    if cfg!(target_arch = "powerpc") {
        if !(USBKEYBOARD_LEDNUM..=USBKEYBOARD_LEDSCROLL).contains(&led) {
            return -1;
        }
        return powerpc_set_leds(LedChange::Set {
            mask: 1u8 << led,
            on,
        });
    }
    if !keyboard_host_compatibility_enabled() {
        return -1;
    }
    set_led_bit(led, on)
}

pub fn toggle_led(led: i32) -> i32 {
    if cfg!(target_arch = "powerpc") {
        if !(USBKEYBOARD_LEDNUM..=USBKEYBOARD_LEDSCROLL).contains(&led) {
            return -1;
        }
        return powerpc_set_leds(LedChange::Toggle(1u8 << led));
    }
    if !keyboard_host_compatibility_enabled() {
        return -1;
    }
    if !USB_CONNECTED.load(Ordering::Acquire) {
        return -1;
    }
    if !(USBKEYBOARD_LEDNUM..=USBKEYBOARD_LEDSCROLL).contains(&led) {
        return -1;
    }
    let mask = 1u8 << led;
    LED_BITS.fetch_xor(mask, Ordering::AcqRel);
    1
}

#[cfg(target_arch = "powerpc")]
unsafe extern "C" fn keyboard_thread_main(_arg: *mut c_void) -> *mut c_void {
    let mut polls = 0u32;
    while !KBD_THREAD_QUIT.load(Ordering::Acquire) {
        if polls == 0 && !is_connected() {
            let _ = unsafe { open(None) };
        }
        if is_connected() {
            let _ = scan();
        }
        // C's stdin buffer thread consumes the same public event FIFO.
        // Consume at most one event per poll while the 255-byte ring has room.
        pump_stdin_event();
        polls = (polls + 1) % KBD_DISCOVERY_INTERVAL_POLLS;
        lwp::sleep_ticks(KBD_POLL_TICKS.max(1));
    }
    core::ptr::null_mut()
}

#[cfg(target_arch = "powerpc")]
fn start_keyboard_thread() -> i32 {
    if KBD_THREAD_RUNNING.load(Ordering::Acquire) {
        return 0;
    }
    KBD_THREAD_QUIT.store(false, Ordering::Release);
    let mut thread = lwp::LWP_THREAD_NULL;
    let rc = unsafe {
        lwp::create_thread(
            &mut thread,
            Some(keyboard_thread_main),
            core::ptr::null_mut(),
            core::ptr::addr_of_mut!(KBD_THREAD_STACK.0)
                .cast::<u8>()
                .cast::<c_void>(),
            KBD_THREAD_STACK_SIZE as u32,
            KBD_THREAD_PRIORITY,
        )
    };
    if rc != lwp::LWP_SUCCESSFUL {
        return -6;
    }
    unsafe { KBD_THREAD = thread };
    KBD_THREAD_RUNNING.store(true, Ordering::Release);
    0
}

#[doc(hidden)]
pub fn start_worker_before_stdin_install(
    start_worker: impl FnOnce() -> i32,
    install_stdin: impl FnOnce(),
) -> i32 {
    let result = start_worker();
    if result == 0 {
        install_stdin();
    }
    result
}

#[cfg(target_arch = "powerpc")]
fn stop_keyboard_thread() {
    if !KBD_THREAD_RUNNING.swap(false, Ordering::AcqRel) {
        return;
    }
    KBD_THREAD_QUIT.store(true, Ordering::Release);
    let thread = unsafe { KBD_THREAD };
    if thread != lwp::LWP_THREAD_NULL {
        let _ = unsafe { lwp::join_thread(thread, core::ptr::null_mut()) };
    }
    unsafe { KBD_THREAD = lwp::LWP_THREAD_NULL };
}

#[cfg(target_arch = "powerpc")]
fn keyboard_init_provider_gate(status: i32) -> Result<(), i32> {
    // Only this high-level shared USB failure maps to -1; raw USB keeps its result.
    if status == IPC_OK { Ok(()) } else { Err(-1) }
}

/// # Safety
///
/// `keypress_cb` must remain valid for the duration of the keyboard layer if a
/// future backend begins invoking it.
pub unsafe fn init(keypress_cb: KeyPressCallback) -> i32 {
    if cfg!(target_arch = "powerpc") {
        if !USB_INITIALIZED.load(Ordering::Acquire)
            && let Err(error) = keyboard_init_provider_gate(initialize())
        {
            return error;
        }
        select_keyboard_layout(ogc_conf::get_language);
        KEYBOARD_INITIALIZED.store(true, Ordering::Release);
        unsafe {
            KEYBOARD_CALLBACK = keypress_cb;
        }
        ACTIVE_MODIFIERS.store(0, Ordering::Release);
        let _ = queue_flush();
        let thread_result = start_worker_before_stdin_install(start_keyboard_thread, || {
            if keypress_cb.is_some() {
                stdin_key_clear();
                let previous =
                    unsafe { ogc_sysbase::set_stdin_device(core::ptr::addr_of!(STDIN_DEVICE)) };
                if previous != core::ptr::addr_of!(STDIN_DEVICE) {
                    unsafe { PREVIOUS_STDIN_DEVICE = previous };
                }
            }
        });
        if thread_result != 0 {
            KEYBOARD_INITIALIZED.store(false, Ordering::Release);
            unsafe { KEYBOARD_CALLBACK = None };
            return thread_result;
        }
        return 0;
    }
    if !keyboard_host_compatibility_enabled() {
        return -1;
    }
    if !USB_INITIALIZED.load(Ordering::Acquire) {
        let result = initialize();
        if result != IPC_OK {
            return result;
        }
    }
    KEYBOARD_INITIALIZED.store(true, Ordering::Release);
    unsafe {
        KEYBOARD_CALLBACK = keypress_cb;
    }
    ACTIVE_MODIFIERS.store(0, Ordering::Release);
    let _ = queue_flush();
    if keypress_cb.is_some() {
        stdin_key_clear();
    }
    0
}

pub fn deinit() -> i32 {
    if !cfg!(target_arch = "powerpc") && !keyboard_host_compatibility_enabled() {
        return -1;
    }
    #[cfg(target_arch = "powerpc")]
    stop_keyboard_thread();
    // C exposes no close result, but Rust returns a failed transport close
    // after completing local keyboard cleanup.
    let close_result = try_close();
    USB_LAST_STATUS.store(close_result, Ordering::Release);
    KEYBOARD_INITIALIZED.store(false, Ordering::Release);
    unsafe {
        KEYBOARD_CALLBACK = None;
    }
    #[cfg(target_arch = "powerpc")]
    unsafe {
        let _ = ogc_sysbase::restore_stdin_device(
            core::ptr::addr_of!(STDIN_DEVICE),
            PREVIOUS_STDIN_DEVICE,
        );
        PREVIOUS_STDIN_DEVICE = core::ptr::null();
    }
    flush_events();
    if close_result < 0 { close_result } else { 1 }
}

/// # Safety
///
/// `event` must be a valid writable pointer.
pub unsafe fn get_event(event: *mut KeyboardEvent) -> i32 {
    if cfg!(target_arch = "powerpc") {
        if event.is_null() {
            return 0;
        }
        let Some(next) = queue_pop() else {
            return 0;
        };
        unsafe {
            *event = next;
        }
        return 1;
    }
    if !keyboard_host_compatibility_enabled() {
        return 0;
    }
    if event.is_null() {
        return 0;
    }
    let Some(next) = queue_pop() else {
        return 0;
    };
    unsafe {
        *event = next;
    }
    1
}

#[cfg(all(test, target_arch = "powerpc"))]
mod stdin_tests {
    use super::*;

    static CALLBACK_COUNT: AtomicU8 = AtomicU8::new(0);
    static CALLBACK_BYTE: AtomicU8 = AtomicU8::new(0);

    unsafe extern "C" fn record_keypress(symbol: c_char) {
        CALLBACK_BYTE.store(symbol as u8, Ordering::Release);
        CALLBACK_COUNT.fetch_add(1, Ordering::AcqRel);
    }

    #[test]
    fn stdin_pump_consumes_public_event_fifo() {
        stdin_key_clear();
        let _ = queue_flush();
        unsafe { KEYBOARD_CALLBACK = Some(record_keypress) };
        assert!(queue_push(KeyboardEvent {
            type_: KEYBOARD_CONNECTED,
            modifiers: 0,
            keycode: 0,
            symbol: 0,
        }));
        assert!(queue_push(KeyboardEvent {
            type_: KEYBOARD_PRESSED,
            modifiers: 0,
            keycode: 4,
            symbol: b'a' as u16,
        }));

        pump_stdin_event();
        assert_eq!(queue_pop().map(|event| event.type_), Some(KEYBOARD_PRESSED));
        assert_eq!(stdin_key_pop(), None);

        assert!(queue_push(KeyboardEvent {
            type_: KEYBOARD_PRESSED,
            modifiers: 0,
            keycode: 4,
            symbol: b'a' as u16,
        }));
        pump_stdin_event();
        assert_eq!(stdin_key_pop(), Some(b'a'));
        unsafe { KEYBOARD_CALLBACK = None };
        let _ = queue_flush();
    }

    #[test]
    fn stdin_callback_runs_once_when_read_consumes_key() {
        CALLBACK_COUNT.store(0, Ordering::Release);
        CALLBACK_BYTE.store(0, Ordering::Release);
        stdin_key_clear();
        let _ = queue_flush();
        ACTIVE_MODIFIERS.store(0, Ordering::Release);
        KEYBOARD_INITIALIZED.store(true, Ordering::Release);
        unsafe { KEYBOARD_CALLBACK = Some(record_keypress) };

        submit_usb_event(USBKEYBOARD_PRESSED, 4);
        assert_eq!(CALLBACK_COUNT.load(Ordering::Acquire), 0);

        let mut byte = 0;
        let result = unsafe {
            keyboard_stdin_read(core::ptr::null_mut(), core::ptr::null_mut(), &mut byte, 1)
        };

        assert_eq!(result, 1);
        assert_eq!(byte as u8, b'a');
        assert_eq!(CALLBACK_COUNT.load(Ordering::Acquire), 1);
        assert_eq!(CALLBACK_BYTE.load(Ordering::Acquire), b'a');

        unsafe { KEYBOARD_CALLBACK = None };
        KEYBOARD_INITIALIZED.store(false, Ordering::Release);
        stdin_key_clear();
    }
}

pub fn flush_events() -> i32 {
    if cfg!(target_arch = "powerpc") {
        return queue_flush();
    }
    if !keyboard_host_compatibility_enabled() {
        return 0;
    }
    queue_flush()
}

#[cfg(all(test, target_arch = "powerpc"))]
fn host_set_device_present(present: bool) {
    HOST_DEVICE_PRESENT.store(present, Ordering::Release);
}

#[cfg(all(test, target_arch = "powerpc"))]
fn host_set_scan_report(modifiers: u16, keycodes: [u8; MAX_SCAN_KEYS]) {
    unsafe {
        NEXT_SCAN = ScanSnapshot {
            modifiers,
            keycodes,
        };
    }
}

#[cfg(all(test, target_arch = "powerpc"))]
fn host_led_bits() -> u8 {
    LED_BITS.load(Ordering::Acquire)
}

#[cfg(all(test, target_arch = "powerpc"))]
mod tests {
    use super::*;
    use core::mem::{align_of, offset_of, size_of};
    use core::sync::atomic::AtomicBool;
    use core::sync::atomic::{AtomicI32, AtomicU32};

    static TEST_LOCK: AtomicBool = AtomicBool::new(false);
    static CALLBACK_EVENTS: AtomicU32 = AtomicU32::new(0);
    static CALLBACK_LAST_TYPE: AtomicI32 = AtomicI32::new(-1);
    static CALLBACK_LAST_KEY: AtomicU8 = AtomicU8::new(0);

    struct TestGuard;

    impl Drop for TestGuard {
        fn drop(&mut self) {
            let _ = deinit();
            let _ = queue_flush();
            host_set_device_present(false);
            CALLBACK_EVENTS.store(0, Ordering::Release);
            CALLBACK_LAST_TYPE.store(-1, Ordering::Release);
            CALLBACK_LAST_KEY.store(0, Ordering::Release);
            TEST_LOCK.store(false, Ordering::Release);
        }
    }

    fn test_guard() -> TestGuard {
        while TEST_LOCK
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let _ = deinitialize();
        let _ = flush_events();
        TestGuard
    }

    unsafe extern "C" fn event_cb(event: UsbKeyboardEvent) {
        CALLBACK_EVENTS.fetch_add(1, Ordering::AcqRel);
        CALLBACK_LAST_TYPE.store(event.type_, Ordering::Release);
        CALLBACK_LAST_KEY.store(event.key_code, Ordering::Release);
    }

    #[test]
    fn constants_and_abi_shapes_match_headers() {
        let _guard = test_guard();
        assert_eq!(MOD_SHIFT_L, 1);
        assert_eq!(MOD_NUMLOCK, 1 << 9);
        assert_eq!(KEYBOARD_CONNECTED, 0);
        assert_eq!(KEYBOARD_RELEASED, 3);
        assert_eq!(USBKEYBOARD_PRESSED, 0);
        assert_eq!(USBKEYBOARD_DISCONNECTED, 2);
        assert_eq!(USBKEYBOARD_LEDNUM, 0);
        assert_eq!(USBKEYBOARD_LEDSCROLL, 2);

        assert_eq!(size_of::<KeyboardEvent>(), 12);
        assert_eq!(align_of::<KeyboardEvent>(), align_of::<i32>());
        assert_eq!(offset_of!(KeyboardEvent, type_), 0);
        assert_eq!(offset_of!(KeyboardEvent, modifiers), 4);
        assert_eq!(offset_of!(KeyboardEvent, keycode), 6);
        assert_eq!(offset_of!(KeyboardEvent, symbol), 8);

        assert_eq!(size_of::<UsbKeyboardEvent>(), 8);
        assert_eq!(offset_of!(UsbKeyboardEvent, type_), 0);
        assert_eq!(offset_of!(UsbKeyboardEvent, key_code), 4);
    }

    #[test]
    fn modifier_keycodes_match_libogc_mapping() {
        let _guard = test_guard();
        assert_eq!(modifier_mask_for_keycode(224), MOD_CONTROL_L);
        assert_eq!(modifier_mask_for_keycode(225), MOD_SHIFT_L);
        assert_eq!(modifier_mask_for_keycode(226), MOD_META_L);
        assert_eq!(modifier_mask_for_keycode(227), 0);
        assert_eq!(modifier_mask_for_keycode(228), MOD_CONTROL_R);
        assert_eq!(modifier_mask_for_keycode(229), MOD_SHIFT_R);
        assert_eq!(modifier_mask_for_keycode(230), MOD_META_R);
        assert_eq!(modifier_mask_for_keycode(231), 0);
    }

    #[test]
    fn lock_keys_toggle_c_modifiers_and_leds() {
        let _guard = test_guard();

        assert_eq!(
            lock_modifier_report(0, 57, true),
            Some((MOD_CAPSLOCK, USBKEYBOARD_LEDCAPS, true))
        );
        assert_eq!(
            lock_modifier_report(MOD_CAPSLOCK, 57, true),
            Some((0, USBKEYBOARD_LEDCAPS, false))
        );
        assert_eq!(
            lock_modifier_report(0, 71, true),
            Some((MOD_HOLDSCREEN, USBKEYBOARD_LEDSCROLL, true))
        );
        assert_eq!(
            lock_modifier_report(0, 83, true),
            Some((MOD_NUMLOCK, USBKEYBOARD_LEDNUM, true))
        );
        assert_eq!(lock_modifier_report(0, 4, true), None);
        assert_eq!(
            lock_modifier_report(MOD_CAPSLOCK, 57, false),
            Some((MOD_CAPSLOCK, USBKEYBOARD_LEDCAPS, true))
        );
        assert_eq!(
            lock_modifier_report(0, 57, false),
            Some((0, USBKEYBOARD_LEDCAPS, false))
        );
        assert_eq!(lock_modifier_report(0, 4, false), None);
    }

    #[test]
    fn modifier_and_lock_key_events_keep_libogc_symbols() {
        let _guard = test_guard();
        let _ = queue_flush();
        ACTIVE_MODIFIERS.store(0, Ordering::Release);
        KEYBOARD_INITIALIZED.store(true, Ordering::Release);

        // C's US map emits KS_Caps_Lock for HID code 57 after toggling the
        // Caps Lock state, and KS_Shift_L for code 225.
        submit_usb_event(USBKEYBOARD_PRESSED, 57);
        let caps = queue_pop().expect("Caps Lock event is queued");
        assert_eq!(caps.keycode, 57);
        assert_eq!(caps.symbol, 0xf105);
        assert_eq!(caps.modifiers, MOD_CAPSLOCK);

        submit_usb_event(USBKEYBOARD_PRESSED, 225);
        let shift = queue_pop().expect("Shift event is queued");
        assert_eq!(shift.keycode, 225);
        assert_eq!(shift.symbol, 0xf101);
        assert_eq!(shift.modifiers, MOD_CAPSLOCK | MOD_SHIFT_L);
    }

    #[test]
    fn function_keys_match_libogc_symbols() {
        for (offset, keycode) in (58u8..=69).enumerate() {
            let offset = offset as u16;
            for modifiers in [0, MOD_CONTROL_L, MOD_META_L, MOD_MODESHIFT] {
                assert_eq!(
                    function_key_symbol(keycode, modifiers),
                    Some(KS_LOWER_F1 + offset)
                );
            }
            for modifiers in [
                MOD_SHIFT_L,
                MOD_SHIFT_R,
                MOD_SHIFTLOCK,
                MOD_CAPSLOCK,
                MOD_CAPSLOCK | MOD_SHIFT_L,
            ] {
                assert_eq!(
                    function_key_symbol(keycode, modifiers),
                    Some(KS_F1 + offset)
                );
            }
        }
        assert_eq!(function_key_symbol(120, 0), None);
        assert_eq!(KS_F20, 0xf353);
    }

    #[test]
    fn event_queue_grows_past_the_old_ring_limit() {
        let _guard = test_guard();
        let _ = queue_flush();
        for index in 0..64u8 {
            assert!(queue_push(KeyboardEvent {
                type_: KEYBOARD_PRESSED,
                modifiers: 0,
                keycode: index,
                symbol: u16::from(index),
            }));
        }
        for index in 0..64u8 {
            assert_eq!(queue_pop().map(|event| event.keycode), Some(index));
        }
        assert_eq!(queue_pop(), None);
    }

    #[test]
    fn stdin_queue_matches_libogc_ring_capacity() {
        let _guard = test_guard();
        stdin_key_clear();
        for value in 0..STDIN_BUFFER_CAPACITY {
            assert!(stdin_key_try_push(value as u8));
        }
        assert!(!stdin_key_try_push(0xff));
        for value in 0..STDIN_BUFFER_CAPACITY {
            assert_eq!(stdin_key_pop(), Some(value as u8));
        }
        assert_eq!(stdin_key_pop(), None);
    }

    #[test]
    fn return_key_matches_libogc_carriage_return_symbol() {
        let _guard = test_guard();
        for layout in 0..=6 {
            KEYBOARD_LAYOUT.store(layout, Ordering::Release);
            assert_eq!(translate_symbol(40, 0), 0x000d, "layout {layout}");
            assert_eq!(translate_symbol(40, MOD_SHIFT_L), 0x000d, "layout {layout}");
        }
    }

    #[test]
    fn layout_names_and_console_layouts_change_symbol_translation() {
        let _guard = test_guard();
        assert_eq!(layout_from_name(b"de"), Some(1));
        assert_eq!(layout_from_name(b"fr-azerty"), Some(2));
        assert_eq!(layout_from_name(b"es"), Some(3));
        assert_eq!(layout_from_name(b"it"), Some(4));
        assert_eq!(layout_from_name(b"nl"), Some(5));
        assert_eq!(layout_from_name(b"jp"), Some(6));
        assert_eq!(layout_from_name(b"unknown"), None);

        KEYBOARD_LAYOUT.store(0, Ordering::Release);
        assert_eq!(translate_symbol(28, 0), b'y' as u16);
        KEYBOARD_LAYOUT.store(1, Ordering::Release);
        assert_eq!(translate_symbol(28, 0), b'z' as u16);
        KEYBOARD_LAYOUT.store(2, Ordering::Release);
        assert_eq!(translate_symbol(20, 0), b'a' as u16);
        assert_eq!(translate_symbol(20, MOD_CAPSLOCK), b'A' as u16);
        assert_eq!(translate_symbol(16, MOD_CAPSLOCK), b',' as u16);
        KEYBOARD_LAYOUT.store(3, Ordering::Release);
        assert_eq!(translate_symbol(51, MOD_CAPSLOCK), 0x00d1);
    }

    #[test]
    fn keyboard_map_matches_c_file_size_limits() {
        assert_eq!(layout_from_map_contents(b"de"), Some(1));
        assert_eq!(layout_from_map_contents(b""), None);
        assert_eq!(layout_from_map_contents(&[b'd'; 64]), None);
    }

    #[test]
    fn selected_layouts_translate_shifted_and_unshifted_symbols() {
        let _guard = test_guard();
        let expected = [
            (1, 45, 0x00df, b'?' as u16),
            (2, 31, 0x00e9, b'2' as u16),
            (3, 51, 0x00f1, 0x00d1),
            (4, 47, 0x00e8, 0x00e9),
            (5, 46, 0x00b0, 0),
            (6, 47, b'@' as u16, b'`' as u16),
        ];
        for (layout, key, plain, shifted) in expected {
            assert_eq!(layout_symbol(layout, key, false), Some(plain));
            assert_eq!(layout_symbol(layout, key, true), Some(shifted));
        }
        assert_eq!(
            layout_from_console_language(ogc_conf::CONF_LANG_JAPANESE as i32),
            6
        );
        assert_eq!(
            layout_from_console_language(ogc_conf::CONF_LANG_ENGLISH as i32),
            0
        );
    }

    #[test]
    fn all_selected_layouts_match_reference_number_row() {
        let _guard = test_guard();
        let expected: [[(u16, u16); 10]; 7] = [
            [
                (49, 33),
                (50, 64),
                (51, 35),
                (52, 36),
                (53, 37),
                (54, 94),
                (55, 38),
                (56, 42),
                (57, 40),
                (48, 41),
            ],
            [
                (49, 33),
                (50, 34),
                (51, 0x00a7),
                (52, 36),
                (53, 37),
                (54, 38),
                (55, 47),
                (56, 40),
                (57, 41),
                (48, 61),
            ],
            [
                (38, 49),
                (0x00e9, 50),
                (34, 51),
                (39, 52),
                (40, 53),
                (45, 54),
                (0x00e8, 55),
                (95, 56),
                (0x00e7, 57),
                (0x00e0, 48),
            ],
            [
                (49, 33),
                (50, 34),
                (51, 0x00b7),
                (52, 36),
                (53, 37),
                (54, 38),
                (55, 47),
                (56, 40),
                (57, 41),
                (48, 61),
            ],
            [
                (49, 33),
                (50, 34),
                (51, 0x00a3),
                (52, 36),
                (53, 37),
                (54, 38),
                (55, 47),
                (56, 40),
                (57, 41),
                (48, 61),
            ],
            [
                (49, 33),
                (50, 34),
                (51, 35),
                (52, 36),
                (53, 37),
                (54, 38),
                (55, 95),
                (56, 40),
                (57, 41),
                (48, 39),
            ],
            [
                (49, 33),
                (50, 34),
                (51, 35),
                (52, 36),
                (53, 37),
                (54, 38),
                (55, 39),
                (56, 40),
                (57, 41),
                (48, 48),
            ],
        ];
        for (layout, row) in expected.iter().enumerate() {
            KEYBOARD_LAYOUT.store(layout as u8, Ordering::Release);
            for (offset, &(plain, shifted)) in row.iter().enumerate() {
                let code = 30 + offset as u8;
                assert_eq!(
                    translate_symbol(code, 0),
                    plain,
                    "layout {layout}, key {code}"
                );
                assert_eq!(
                    translate_symbol(code, MOD_SHIFT_L),
                    shifted,
                    "shifted layout {layout}, key {code}"
                );
            }
        }
    }

    #[test]
    fn selected_layout_letters_and_punctuation_match_reference_pairs() {
        let _guard = test_guard();
        let expected = [
            (0, 4, b'a' as u16, b'A' as u16),
            (1, 28, b'z' as u16, b'Z' as u16),
            (2, 4, b'q' as u16, b'Q' as u16),
            (3, 51, 0x00f1, 0x00d1),
            (4, 51, 0x00f2, 0x00c7),
            (5, 45, b'/' as u16, b'?' as u16),
            (6, 48, b'[' as u16, b'{' as u16),
        ];
        for (layout, key, plain, shifted) in expected {
            KEYBOARD_LAYOUT.store(layout, Ordering::Release);
            assert_eq!(translate_symbol(key, 0), plain);
            assert_eq!(translate_symbol(key, MOD_SHIFT_L), shifted);
        }

        for (layout, key, plain, shifted) in [
            (1, 49, b'#' as u16, b'\'' as u16),
            (2, 56, b'!' as u16, 0x00a7),
            (3, 46, 0x00a1, 0x00bf),
            (4, 51, 0x00f2, 0x00c7),
            (5, 55, b'.' as u16, b':' as u16),
            (6, 51, b';' as u16, b'+' as u16),
        ] {
            KEYBOARD_LAYOUT.store(layout, Ordering::Release);
            assert_eq!(translate_symbol(key, 0), plain);
            assert_eq!(translate_symbol(key, MOD_SHIFT_L), shifted);
        }
    }

    #[test]
    fn every_selected_layout_maps_the_full_number_row() {
        let _guard = test_guard();
        let rows: [[(u16, u16); 10]; 7] = [
            [
                (b'1' as u16, b'!' as u16),
                (b'2' as u16, b'@' as u16),
                (b'3' as u16, b'#' as u16),
                (b'4' as u16, b'$' as u16),
                (b'5' as u16, b'%' as u16),
                (b'6' as u16, b'^' as u16),
                (b'7' as u16, b'&' as u16),
                (b'8' as u16, b'*' as u16),
                (b'9' as u16, b'(' as u16),
                (b'0' as u16, b')' as u16),
            ],
            [
                (b'1' as u16, b'!' as u16),
                (b'2' as u16, b'"' as u16),
                (b'3' as u16, 0x00a7),
                (b'4' as u16, b'$' as u16),
                (b'5' as u16, b'%' as u16),
                (b'6' as u16, b'&' as u16),
                (b'7' as u16, b'/' as u16),
                (b'8' as u16, b'(' as u16),
                (b'9' as u16, b')' as u16),
                (b'0' as u16, b'=' as u16),
            ],
            [
                (b'&' as u16, b'1' as u16),
                (0x00e9, b'2' as u16),
                (b'"' as u16, b'3' as u16),
                (b'\'' as u16, b'4' as u16),
                (b'(' as u16, b'5' as u16),
                (b'-' as u16, b'6' as u16),
                (0x00e8, b'7' as u16),
                (b'_' as u16, b'8' as u16),
                (0x00e7, b'9' as u16),
                (0x00e0, b'0' as u16),
            ],
            [
                (b'1' as u16, b'!' as u16),
                (b'2' as u16, b'"' as u16),
                (b'3' as u16, 0x00b7),
                (b'4' as u16, b'$' as u16),
                (b'5' as u16, b'%' as u16),
                (b'6' as u16, b'&' as u16),
                (b'7' as u16, b'/' as u16),
                (b'8' as u16, b'(' as u16),
                (b'9' as u16, b')' as u16),
                (b'0' as u16, b'=' as u16),
            ],
            [
                (b'1' as u16, b'!' as u16),
                (b'2' as u16, b'"' as u16),
                (b'3' as u16, 0x00a3),
                (b'4' as u16, b'$' as u16),
                (b'5' as u16, b'%' as u16),
                (b'6' as u16, b'&' as u16),
                (b'7' as u16, b'/' as u16),
                (b'8' as u16, b'(' as u16),
                (b'9' as u16, b')' as u16),
                (b'0' as u16, b'=' as u16),
            ],
            [
                (b'1' as u16, b'!' as u16),
                (b'2' as u16, b'"' as u16),
                (b'3' as u16, b'#' as u16),
                (b'4' as u16, b'$' as u16),
                (b'5' as u16, b'%' as u16),
                (b'6' as u16, b'&' as u16),
                (b'7' as u16, b'_' as u16),
                (b'8' as u16, b'(' as u16),
                (b'9' as u16, b')' as u16),
                (b'0' as u16, b'\'' as u16),
            ],
            [
                (b'1' as u16, b'!' as u16),
                (b'2' as u16, b'"' as u16),
                (b'3' as u16, b'#' as u16),
                (b'4' as u16, b'$' as u16),
                (b'5' as u16, b'%' as u16),
                (b'6' as u16, b'&' as u16),
                (b'7' as u16, b'\'' as u16),
                (b'8' as u16, b'(' as u16),
                (b'9' as u16, b')' as u16),
                (b'0' as u16, b'0' as u16),
            ],
        ];
        for (layout, row) in rows.iter().enumerate() {
            KEYBOARD_LAYOUT.store(layout as u8, Ordering::Release);
            for (offset, &(plain, shifted)) in row.iter().enumerate() {
                let key = 30 + offset as u8;
                assert_eq!(
                    translate_symbol(key, 0),
                    plain,
                    "layout {layout}, key {key}"
                );
                assert_eq!(
                    translate_symbol(key, MOD_SHIFT_L),
                    shifted,
                    "shifted layout {layout}, key {key}"
                );
            }
        }
    }

    #[test]
    fn exports_exist() {
        let _guard = test_guard();
        let _ = init as unsafe fn(KeyPressCallback) -> i32;
        let _ = deinit as fn() -> i32;
        let _ = get_event as unsafe fn(*mut KeyboardEvent) -> i32;
        let _ = flush_events as fn() -> i32;
        let _ = initialize as fn() -> i32;
        let _ = deinitialize as fn() -> i32;
        let _ = open as unsafe fn(EventCallback) -> i32;
        let _ = close as fn();
        let _ = try_close as fn() -> i32;
        let _ = last_status as fn() -> i32;
        let _ = is_connected as fn() -> bool;
        let _ = scan as fn() -> i32;
        let _ = set_led as fn(i32, bool) -> i32;
        let _ = toggle_led as fn(i32) -> i32;
    }

    #[test]
    fn init_deinit_and_flush_lifecycle_are_host_compat() {
        let _guard = test_guard();
        unsafe {
            assert_eq!(init(None), 0);
        }
        let event = KeyboardEvent {
            type_: KEYBOARD_CONNECTED,
            modifiers: 0,
            keycode: 0,
            symbol: 0,
        };
        assert!(queue_push(event));
        assert_eq!(flush_events(), 1);
        assert_eq!(deinit(), 1);
        assert!(!is_connected());
        assert_eq!(flush_events(), 0);
    }

    #[test]
    fn keyboard_deinit_keeps_shared_usb_service_initialized() {
        let _guard = test_guard();
        assert_eq!(initialize(), 0);
        unsafe {
            assert_eq!(init(None), 0);
        }

        assert_eq!(deinit(), 1);
        assert!(USB_INITIALIZED.load(Ordering::Acquire));

        // The keyboard client has closed, but the shared USB service remains
        // available to other USB clients.
        assert_eq!(initialize(), 0);
        assert!(USB_INITIALIZED.load(Ordering::Acquire));
    }

    #[test]
    fn failed_keyboard_close_clears_state_and_preserves_handle_for_retry() {
        let _guard = test_guard();
        let mut kbd = UsbKeyboardDevice {
            connected: true,
            fd: 17,
            cb: Some(event_cb),
            leds: 0b111,
            ep: 0x81,
            ..UsbKeyboardDevice::new()
        };
        CALLBACK_PRESENT.store(true, Ordering::Release);
        USB_CONNECTED.store(true, Ordering::Release);
        LED_BITS.store(0b111, Ordering::Release);
        unsafe {
            USB_CALLBACK = Some(event_cb);
        }

        let result = close_powerpc_keyboard_with(&mut kbd, |_, _| usb::USB_OK, |_| -77);

        assert_eq!(result, -77);
        assert_eq!(kbd.fd, 17);
        assert!(!kbd.connected);
        assert!(kbd.cb.is_none());
        assert_eq!(kbd.leds, 0);
        assert!(!CALLBACK_PRESENT.load(Ordering::Acquire));
        assert!(!USB_CONNECTED.load(Ordering::Acquire));
        assert_eq!(LED_BITS.load(Ordering::Acquire), 0);
        let usb_callback = unsafe { USB_CALLBACK };
        assert!(usb_callback.is_none());
    }

    #[test]
    fn failed_poll_thread_creation_keeps_previous_stdin_device() {
        let previous_stdin = core::cell::Cell::new(0x1234usize);
        let result = start_worker_before_stdin_install(|| -6, || previous_stdin.set(0x5678usize));

        assert_eq!(result, -6);
        assert_eq!(previous_stdin.get(), 0x1234);
    }

    #[test]
    fn open_close_and_is_connected_follow_host_device_presence() {
        let _guard = test_guard();
        assert_eq!(initialize(), 0);
        assert_eq!(unsafe { open(None) }, -3);
        host_set_device_present(true);
        assert_eq!(unsafe { open(Some(event_cb)) }, 1);
        assert!(is_connected());
        close();
        assert!(!is_connected());
        assert_eq!(
            CALLBACK_LAST_TYPE.load(Ordering::Acquire),
            USBKEYBOARD_DISCONNECTED
        );
    }

    #[test]
    fn scan_with_no_device_and_host_device_behaves_as_expected() {
        let _guard = test_guard();
        unsafe {
            assert_eq!(init(None), 0);
        }
        assert_eq!(scan(), -1);
        host_set_device_present(true);
        assert_eq!(unsafe { open(Some(event_cb)) }, 1);

        let mut event = KeyboardEvent::default();
        unsafe {
            assert_eq!(get_event(&mut event), 1);
        }
        assert_eq!(event.type_, KEYBOARD_CONNECTED);

        host_set_scan_report(0x02, [4, 0, 0, 0, 0, 0]);
        assert_eq!(scan(), 0);
        assert_eq!(CALLBACK_EVENTS.load(Ordering::Acquire), 2);
        assert_eq!(
            CALLBACK_LAST_TYPE.load(Ordering::Acquire),
            USBKEYBOARD_PRESSED
        );
        assert_eq!(CALLBACK_LAST_KEY.load(Ordering::Acquire), b'A');
    }

    #[test]
    fn event_dequeue_and_flush_behavior_is_host_compat() {
        let _guard = test_guard();
        unsafe {
            assert_eq!(init(None), 0);
        }
        host_set_device_present(true);
        assert_eq!(unsafe { open(None) }, 1);
        host_set_scan_report(0, [30, 0, 0, 0, 0, 0]);
        assert_eq!(scan(), 0);
        host_set_scan_report(0, [0, 0, 0, 0, 0, 0]);
        assert_eq!(scan(), 0);

        let mut first = KeyboardEvent::default();
        let mut second = KeyboardEvent::default();
        let mut third = KeyboardEvent::default();
        unsafe {
            assert_eq!(get_event(&mut first), 1);
            assert_eq!(get_event(&mut second), 1);
            assert_eq!(get_event(&mut third), 1);
        }
        assert_eq!(first.type_, KEYBOARD_CONNECTED);
        assert_eq!(second.type_, KEYBOARD_PRESSED);
        assert_eq!(second.keycode, 30);
        assert_eq!(second.symbol, b'1' as u16);
        assert_eq!(third.type_, KEYBOARD_RELEASED);
        assert_eq!(third.keycode, 30);
        assert_eq!(third.symbol, b'1' as u16);
        assert_eq!(flush_events(), 0);
    }

    #[test]
    fn led_set_and_toggle_behavior_is_host_compat() {
        let _guard = test_guard();
        assert_eq!(initialize(), 0);
        host_set_device_present(true);
        assert_eq!(unsafe { open(None) }, 1);
        assert_eq!(set_led(USBKEYBOARD_LEDNUM, true), 1);
        assert_eq!(host_led_bits(), 1);
        assert_eq!(set_led(USBKEYBOARD_LEDCAPS, true), 1);
        assert_eq!(host_led_bits(), 0b11);
        assert_eq!(toggle_led(USBKEYBOARD_LEDNUM), 1);
        assert_eq!(host_led_bits(), 0b10);
        assert_eq!(toggle_led(USBKEYBOARD_LEDSCROLL), 1);
        assert_eq!(host_led_bits(), 0b110);
    }

    #[test]
    fn invalid_inputs_keep_c_style_failure_codes() {
        let _guard = test_guard();
        let mut event = KeyboardEvent::default();
        assert_eq!(unsafe { get_event(core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { get_event(&mut event) }, 0);
        assert_eq!(set_led(USBKEYBOARD_LEDNUM, true), -1);
        assert_eq!(toggle_led(USBKEYBOARD_LEDCAPS), -1);
        assert_eq!(unsafe { open(None) }, -1);
        assert_eq!(scan(), -1);
        assert_eq!(unsafe { init(None) }, 0);
        host_set_device_present(true);
        assert_eq!(unsafe { open(None) }, 1);
        assert_eq!(set_led(99, true), -1);
        host_set_scan_report(0, [KEY_ERROR, 0, 0, 0, 0, 0]);
        assert_eq!(scan(), 0);
    }
}

/// Exercise production event translation without opening any USB device.
///
/// # Safety
/// Call before opening the USB keyboard or starting its worker. The caller
/// must have exclusive access to the keyboard subsystem for this call.
#[cfg(feature = "dolphin-probe-hooks")]
#[doc(hidden)]
pub unsafe fn dolphin_symbol_probe() -> (bool, bool, bool) {
    if KEYBOARD_INITIALIZED.swap(true, Ordering::AcqRel) {
        return (false, false, false);
    }
    let original_layout = KEYBOARD_LAYOUT.swap(1, Ordering::AcqRel);
    let press = |key| submit_usb_event(USBKEYBOARD_PRESSED, key);
    let release = |key| submit_usb_event(USBKEYBOARD_RELEASED, key);
    let symbol = || queue_pop().map(|event| event.symbol);
    reset_scan_state();
    queue_flush();
    press(46);
    let suppressed = symbol().is_none();
    release(46);
    let release_suppressed = symbol().is_none();
    press(4);
    let accented = symbol() == Some(0xe1);
    release(4);
    let accent_release = symbol() == Some(0xe1);
    press(46);
    submit_usb_event(USBKEYBOARD_DISCONNECTED, 0);
    queue_flush();
    press(4);
    let reset = symbol() == Some(b'a' as u16);
    reset_scan_state();
    queue_flush();
    press(225);
    press(230);
    release(230);
    release(225);
    queue_flush();
    press(48);
    let first_suppressed = symbol().is_none();
    release(48);
    let first_release_suppressed = symbol().is_none();
    press(48);
    let multi = symbol() == Some(b'#' as u16);
    let compose = suppressed
        && release_suppressed
        && accented
        && accent_release
        && reset
        && first_suppressed
        && first_release_suppressed
        && multi;

    reset_scan_state();
    queue_flush();
    press(230);
    let mode = queue_pop().is_some_and(|event| event.modifiers & MOD_MODESHIFT != 0);
    press(20);
    let at = symbol() == Some(b'@' as u16);
    release(230);
    queue_flush();
    release(20);
    let stable_release = symbol() == Some(b'@' as u16);
    press(20);
    let normal = symbol() == Some(b'q' as u16);
    reset_scan_state();
    queue_flush();
    press(225);
    press(230);
    release(225);
    queue_flush();
    press(20);
    let bypass = queue_pop()
        .is_some_and(|event| event.symbol == b'@' as u16 && event.modifiers & MOD_COMPOSE == 0);
    let altgr = mode && at && stable_release && normal && bypass;

    KEYBOARD_LAYOUT.store(0, Ordering::Release);
    reset_scan_state();
    queue_flush();
    press(89);
    let navigation = symbol() == Some(0xf29c);
    release(89);
    queue_flush();
    ACTIVE_MODIFIERS.store(MOD_NUMLOCK, Ordering::Release);
    press(89);
    let number = symbol() == Some(0xf231);
    ACTIVE_MODIFIERS.store(MOD_NUMLOCK | MOD_SHIFT_L, Ordering::Release);
    release(89);
    let digit_release = symbol() == Some(0xf231);
    press(89);
    let shifted = symbol() == Some(0xf29c);
    reset_scan_state();
    queue_flush();
    KEYBOARD_LAYOUT.store(original_layout, Ordering::Release);
    KEYBOARD_INITIALIZED.store(false, Ordering::Release);
    (
        compose,
        altgr,
        navigation && number && digit_release && shifted,
    )
}

/// Check German no-dead-key selection and the production event FIFO.
///
/// # Safety
/// Call with exclusive keyboard subsystem access before starting its worker.
#[cfg(feature = "dolphin-probe-hooks")]
#[doc(hidden)]
pub unsafe fn dolphin_de_nodead_probe() -> (bool, bool, bool, bool) {
    if KEYBOARD_INITIALIZED.swap(true, Ordering::AcqRel) {
        return (false, false, false, false);
    }
    let original_layout = KEYBOARD_LAYOUT.load(Ordering::Acquire);
    let press = |key| submit_usb_event(USBKEYBOARD_PRESSED, key);
    let release = |key| submit_usb_event(USBKEYBOARD_RELEASED, key);
    let event = |kind, key, symbol| {
        queue_pop().is_some_and(|e| e.type_ == kind && e.keycode == key && e.symbol == symbol)
    };
    let modifier_pair = |key, column, symbol| {
        reset_scan_state();
        queue_flush();
        if column >= 2 {
            press(230);
        }
        if column % 2 != 0 {
            press(225);
        }
        queue_flush();
        press(key);
        let pressed = event(KEYBOARD_PRESSED, key, symbol);
        if column % 2 != 0 {
            release(225);
        }
        if column >= 2 {
            release(230);
        }
        queue_flush();
        release(key);
        let released = event(KEYBOARD_RELEASED, key, symbol);
        pressed && released
    };
    let german = layout_from_map_contents(b"de\n");
    let nodead = layout_from_map_contents(b"de-nodead\n");
    let selected =
        nodead.is_some() && nodead != german && layout_from_name(b"de-de-nodead") == nodead;
    KEYBOARD_LAYOUT.store(nodead.unwrap_or(0), Ordering::Release);
    let mut overrides = true;
    for (key, expected) in [
        (46, [0x0027, 0x0060, 0x0027, 0x0060]),
        (48, [0x002b, 0x002a, 0x007e, 0x007e]),
        (53, [0x005e, 0x00b0, 0x005e, 0x00b0]),
    ] {
        for (column, symbol) in expected.into_iter().enumerate() {
            overrides &= modifier_pair(key, column, symbol);
        }
    }

    let mut inherited = true;
    for (key, column, symbol) in [(28, 0, 0x007a), (29, 1, 0x0059), (20, 2, 0x0040)] {
        inherited &= modifier_pair(key, column, symbol);
    }
    reset_scan_state();
    queue_flush();
    press(46);
    inherited &= event(KEYBOARD_PRESSED, 46, 0x0027);
    release(46);
    inherited &= event(KEYBOARD_RELEASED, 46, 0x0027);
    press(4);
    inherited &= event(KEYBOARD_PRESSED, 4, 0x0061);
    release(4);
    inherited &= event(KEYBOARD_RELEASED, 4, 0x0061);

    KEYBOARD_LAYOUT.store(german.unwrap_or(0), Ordering::Release);
    reset_scan_state();
    queue_flush();
    press(46);
    release(46);
    let suppressed = queue_pop().is_none();
    press(4);
    let accented = event(KEYBOARD_PRESSED, 4, 0x00e1);
    release(4);
    let accent_release = event(KEYBOARD_RELEASED, 4, 0x00e1);

    reset_scan_state();
    queue_flush();
    KEYBOARD_LAYOUT.store(original_layout, Ordering::Release);
    KEYBOARD_INITIALIZED.store(false, Ordering::Release);
    (
        selected,
        overrides,
        inherited,
        suppressed && accented && accent_release,
    )
}

/// Compare the named Dvorak variant with the pinned C wscons input outcomes.
///
/// # Safety
/// Call with exclusive keyboard subsystem access before starting its worker.
#[cfg(feature = "dolphin-probe-hooks")]
#[doc(hidden)]
pub unsafe fn dolphin_us_dvorak_probe() -> (bool, u16, bool, bool) {
    if KEYBOARD_INITIALIZED.swap(true, Ordering::AcqRel) {
        return (false, 0, false, false);
    }
    let original_layout = KEYBOARD_LAYOUT.load(Ordering::Acquire);
    let check = |key, shift, caps, alt, expected| {
        reset_scan_state();
        queue_flush();
        if caps {
            ACTIVE_MODIFIERS.store(MOD_CAPSLOCK, Ordering::Release);
        }
        if alt {
            submit_usb_event(USBKEYBOARD_PRESSED, 230);
        }
        if shift {
            submit_usb_event(USBKEYBOARD_PRESSED, 225);
        }
        queue_flush();
        submit_usb_event(USBKEYBOARD_PRESSED, key);
        submit_usb_event(USBKEYBOARD_RELEASED, key);
        [KEYBOARD_PRESSED, KEYBOARD_RELEASED]
            .into_iter()
            .all(|kind| {
                queue_pop()
                    .is_some_and(|e| e.keycode == key && e.type_ == kind && e.symbol == expected)
            })
            && queue_pop().is_none()
    };
    let us = layout_from_name(b"us");
    let dvorak = layout_from_map_contents(b"us-dvorak\n");
    let selected = dvorak.is_some() && dvorak != us;

    KEYBOARD_LAYOUT.store(dvorak.unwrap_or(0), Ordering::Release);
    let mut matched = 0;
    // Input/output fixture extracted from ukbd_keydesc_us_dvorak at
    // libogc 635e9e02; fourth column is the C Caps-only ksym_upcase result.
    for (usage, plain, shifted, caps) in [
        (5, 0x0078, 0x0058, 0x0058),
        (6, 0x006a, 0x004a, 0x004a),
        (7, 0x0065, 0x0045, 0x0045),
        (8, 0x002e, 0x003e, 0x002e),
        (9, 0x0075, 0x0055, 0x0055),
        (10, 0x0069, 0x0049, 0x0049),
        (11, 0x0064, 0x0044, 0x0044),
        (12, 0x0063, 0x0043, 0x0043),
        (13, 0x0068, 0x0048, 0x0048),
        (14, 0x0074, 0x0054, 0x0054),
        (15, 0x006e, 0x004e, 0x004e),
        (17, 0x0062, 0x0042, 0x0042),
        (18, 0x0072, 0x0052, 0x0052),
        (19, 0x006c, 0x004c, 0x004c),
        (20, 0x0027, 0x0022, 0x0027),
        (21, 0x0070, 0x0050, 0x0050),
        (22, 0x006f, 0x004f, 0x004f),
        (23, 0x0079, 0x0059, 0x0059),
        (24, 0x0067, 0x0047, 0x0047),
        (25, 0x006b, 0x004b, 0x004b),
        (26, 0x002c, 0x003c, 0x002c),
        (27, 0x0071, 0x0051, 0x0051),
        (28, 0x0066, 0x0046, 0x0046),
        (29, 0x003b, 0x003a, 0x003b),
        (45, 0x005b, 0x007b, 0x005b),
        (46, 0x005d, 0x007d, 0x005d),
        (47, 0x002f, 0x003f, 0x002f),
        (48, 0x003d, 0x002b, 0x003d),
        (51, 0x0073, 0x0053, 0x0053),
        (52, 0x002d, 0x005f, 0x002d),
        (54, 0x0077, 0x0057, 0x0057),
        (55, 0x0076, 0x0056, 0x0056),
        (56, 0x007a, 0x005a, 0x005a),
    ] {
        for (shift, locked, alt, expected) in [
            (false, false, false, plain),
            (true, false, false, shifted),
            (false, true, false, caps),
            (true, true, false, shifted),
            (false, false, true, plain),
            (true, false, true, shifted),
        ] {
            if check(usage, shift, locked, alt, expected) {
                matched += 1;
            }
        }
    }
    let inherited = check(4, false, false, false, 0x0061)
        && check(16, true, false, false, 0x004d)
        && check(30, true, false, false, 0x0021)
        && check(40, false, false, false, 0x000d);
    KEYBOARD_LAYOUT.store(us.unwrap_or(0), Ordering::Release);
    let us_control = check(20, false, false, false, 0x0071)
        && check(20, true, false, false, 0x0051)
        && check(52, false, true, false, 0x0027);
    reset_scan_state();
    queue_flush();
    KEYBOARD_LAYOUT.store(original_layout, Ordering::Release);
    KEYBOARD_INITIALIZED.store(false, Ordering::Release);
    (selected, matched, inherited, us_control)
}

/// Check the two wscons Dvorak Control and Caps Lock overrides.
///
/// # Safety
/// Call with exclusive keyboard subsystem access before starting its worker.
#[cfg(feature = "dolphin-probe-hooks")]
#[doc(hidden)]
pub unsafe fn dolphin_dvorak_swapctrlcaps_probe() -> (bool, bool, bool, bool, bool) {
    if KEYBOARD_INITIALIZED.swap(true, Ordering::AcqRel) {
        return (false, false, false, false, false);
    }

    let original_layout = KEYBOARD_LAYOUT.load(Ordering::Acquire);
    let us = layout_from_name(b"us");
    let dvorak = layout_from_name(b"us-dvorak");
    let swap = layout_from_map_contents(b"us-swapctrlcaps-dvorak\n");
    let selected = swap.is_some() && swap != dvorak && swap != us;
    let reset = |layout: Option<u8>| {
        KEYBOARD_LAYOUT.store(layout.unwrap_or(0), Ordering::Release);
        reset_scan_state();
        queue_flush();
    };
    let press = |key| submit_usb_event(USBKEYBOARD_PRESSED, key);
    let release = |key| submit_usb_event(USBKEYBOARD_RELEASED, key);
    let event = |kind, key, symbol, modifiers| {
        queue_pop().is_some_and(|e| {
            e.type_ == kind && e.keycode == key && e.symbol == symbol && e.modifiers == modifiers
        })
    };
    let pair = |key, symbol, modifiers| {
        press(key);
        let down = event(KEYBOARD_PRESSED, key, symbol, modifiers);
        release(key);
        event(KEYBOARD_RELEASED, key, symbol, modifiers) && down
    };
    let swap = swap.or(dvorak);

    reset(swap);
    press(57);
    let mut caps_to_control = event(KEYBOARD_PRESSED, 57, 0xf103, MOD_CONTROL_L);
    caps_to_control &= pair(5, 0x0078, MOD_CONTROL_L);
    release(57);
    caps_to_control &= event(KEYBOARD_RELEASED, 57, 0xf103, 0);
    caps_to_control &= pair(5, 0x0078, 0);
    press(225);
    queue_flush();
    press(57);
    caps_to_control &= event(KEYBOARD_PRESSED, 57, 0xf103, MOD_CONTROL_L | MOD_SHIFT_L);
    caps_to_control &= pair(5, 0x0058, MOD_CONTROL_L | MOD_SHIFT_L);
    release(57);
    caps_to_control &= event(KEYBOARD_RELEASED, 57, 0xf103, MOD_SHIFT_L);

    reset(swap);
    let mut control_to_caps = pair(224, 0xf105, MOD_CAPSLOCK);
    control_to_caps &= pair(5, 0x0058, MOD_CAPSLOCK);
    press(57);
    control_to_caps &= event(KEYBOARD_PRESSED, 57, 0xf103, MOD_CONTROL_L | MOD_CAPSLOCK);
    control_to_caps &= pair(20, 0x0027, MOD_CONTROL_L | MOD_CAPSLOCK);
    release(57);
    control_to_caps &= event(KEYBOARD_RELEASED, 57, 0xf103, MOD_CAPSLOCK);
    control_to_caps &= pair(224, 0xf105, 0);
    control_to_caps &= pair(5, 0x0078, 0);

    reset(swap);
    let inherited = pair(5, 0x0078, 0) && pair(20, 0x0027, 0) && pair(40, 0x000d, 0);
    reset(dvorak);
    let dvorak_control = pair(5, 0x0078, 0)
        && pair(57, 0xf105, MOD_CAPSLOCK)
        && pair(5, 0x0058, MOD_CAPSLOCK)
        && pair(57, 0xf105, 0);
    reset(us);
    let us_control = pair(5, 0x0062, 0)
        && pair(57, 0xf105, MOD_CAPSLOCK)
        && pair(5, 0x0042, MOD_CAPSLOCK)
        && pair(57, 0xf105, 0);

    reset(Some(original_layout));
    KEYBOARD_INITIALIZED.store(false, Ordering::Release);
    (
        selected,
        caps_to_control,
        control_to_caps,
        inherited,
        dvorak_control && us_control,
    )
}

/// Compare each named Control/Caps variant with the pinned C overlay.
///
/// # Safety
/// Call with exclusive keyboard subsystem access before starting its worker.
#[cfg(feature = "dolphin-probe-hooks")]
#[doc(hidden)]
pub unsafe fn dolphin_parent_swapctrlcaps_probe() -> (u8, u8, u8, u8, bool) {
    if KEYBOARD_INITIALIZED.swap(true, Ordering::AcqRel) {
        return (0, 0, 0, 0, false);
    }
    let original_layout = KEYBOARD_LAYOUT.load(Ordering::Acquire);
    let reset = |layout: Option<u8>| {
        KEYBOARD_LAYOUT.store(layout.unwrap_or(0), Ordering::Release);
        reset_scan_state();
        queue_flush();
    };
    let press = |key| submit_usb_event(USBKEYBOARD_PRESSED, key);
    let release = |key| submit_usb_event(USBKEYBOARD_RELEASED, key);
    let event = |kind, key, symbol, modifiers| {
        queue_pop().is_some_and(|e| {
            e.type_ == kind && e.keycode == key && e.symbol == symbol && e.modifiers == modifiers
        })
    };
    let pair = |key, symbol, modifiers| {
        press(key);
        let down = event(KEYBOARD_PRESSED, key, symbol, modifiers);
        release(key);
        event(KEYBOARD_RELEASED, key, symbol, modifiers) && down
    };
    type SwapLayoutCase = (&'static [u8], &'static [u8], u8, u16, u16);
    let variants: [SwapLayoutCase; 3] = [
        (b"us-swapctrlcaps\n", b"us", 5, 0x0062, 0x0042),
        (b"fr-swapctrlcaps\n", b"fr", 20, 0x0061, 0x0041),
        (b"jp-swapctrlcaps\n", b"jp", 5, 0x0062, 0x0042),
    ];
    let (mut selected, mut momentary, mut toggled, mut inherited) = (0, 0, 0, 0);
    for (case, (name, base, letter, lower, upper)) in variants.into_iter().enumerate() {
        let parent = layout_from_name(base);
        let variant = layout_from_map_contents(name);
        let bit = 1 << case;
        if variant.is_some() && variant != parent {
            selected |= bit;
        }
        let variant = variant.or(parent);

        reset(variant);
        press(57);
        let mut control = event(KEYBOARD_PRESSED, 57, 0xf103, MOD_CONTROL_L);
        control &= pair(letter, lower, MOD_CONTROL_L);
        release(57);
        control &= event(KEYBOARD_RELEASED, 57, 0xf103, 0);
        control &= pair(letter, lower, 0);
        if control {
            momentary |= bit;
        }

        reset(variant);
        let mut caps = pair(224, 0xf105, MOD_CAPSLOCK);
        caps &= pair(letter, upper, MOD_CAPSLOCK);
        press(57);
        caps &= event(KEYBOARD_PRESSED, 57, 0xf103, MOD_CAPSLOCK | MOD_CONTROL_L);
        caps &= pair(letter, upper, MOD_CAPSLOCK | MOD_CONTROL_L);
        release(57);
        caps &= event(KEYBOARD_RELEASED, 57, 0xf103, MOD_CAPSLOCK);
        caps &= pair(224, 0xf105, 0);
        caps &= pair(letter, lower, 0);
        if caps {
            toggled |= bit;
        }

        reset(variant);
        let same_parent = match case {
            0 => {
                let base = pair(20, 0x0071, 0);
                press(225);
                queue_flush();
                pair(31, 0x0040, MOD_SHIFT_L) && base
            }
            1 => {
                let azerty = pair(20, 0x0061, 0) && pair(4, 0x0071, 0);
                press(230);
                queue_flush();
                pair(32, 0x0023, MOD_MODESHIFT) && azerty
            }
            2 => {
                let jis = pair(47, 0x0040, 0);
                press(225);
                queue_flush();
                pair(47, 0x0060, MOD_SHIFT_L) && pair(35, 0x0026, MOD_SHIFT_L) && jis
            }
            _ => false,
        };
        if same_parent {
            inherited |= bit;
        }
    }

    reset(Some(original_layout));
    KEYBOARD_INITIALIZED.store(false, Ordering::Release);
    // SAFETY: same exclusive access; our state and initialization are reset.
    let (name, control, caps, map, ordinary) = unsafe { dolphin_dvorak_swapctrlcaps_probe() };
    (
        selected,
        momentary,
        toggled,
        inherited,
        name && control && caps && map && ordinary,
    )
}

#[cfg(feature = "dolphin-probe-hooks")]
mod nordic_probe_vectors;

/// Compare the named Nordic maps through production keyboard translation.
///
/// # Safety
/// Call with exclusive keyboard subsystem access before starting its worker.
#[cfg(feature = "dolphin-probe-hooks")]
#[doc(hidden)]
pub unsafe fn dolphin_nordic_probe() -> (u8, u16, u16, u8, u8, u8) {
    use probe_fifo::{pair, press, release, reset};

    if KEYBOARD_INITIALIZED.swap(true, Ordering::AcqRel) {
        return (0, 0, 0, 0, 0, 0);
    }
    let original = KEYBOARD_LAYOUT.load(Ordering::Acquire);
    let names: [&[u8]; 6] = [
        b"dk\n",
        b"dk-nodead\n",
        b"sv\n",
        b"sv-nodead\n",
        b"no\n",
        b"no-nodead\n",
    ];
    let (mut selected, mut cells, mut total, mut modes, mut caps, mut inherited) =
        (0, 0, 0, 0, 0, 0);
    let mut seen = [None; 6];
    for (i, name) in names.into_iter().enumerate() {
        let layout = layout_from_map_contents(name);
        let bit = 1 << i;
        if layout.is_some() && !seen[..i].contains(&layout) {
            selected |= bit;
        }
        seen[i] = layout;
        KEYBOARD_LAYOUT.store(layout.unwrap_or(0), Ordering::Release);

        for &(key, groups) in nordic_probe_vectors::ROWS[i] {
            for (column, expected) in groups.into_iter().enumerate() {
                reset();
                if column & 2 != 0 {
                    press(230);
                }
                if column & 1 != 0 {
                    press(225);
                }
                queue_flush();
                let composed = match expected {
                    0x0300 => Some(0x00e0),
                    0x0301 => Some(0x00e1),
                    0x0302 => Some(0x00e2),
                    0x0303 => Some(0x00e3),
                    0x0308 => Some(0x00e4),
                    _ => None,
                };
                let matched = if let Some(output) = composed {
                    press(key);
                    let silent_press = queue_pop().is_none();
                    release(key);
                    let silent_release = queue_pop().is_none();
                    if column & 1 != 0 {
                        release(225);
                    }
                    if column & 2 != 0 {
                        release(230);
                    }
                    queue_flush();
                    pair(4, output) && silent_press && silent_release
                } else {
                    pair(key, expected)
                };
                total += 1;
                if matched {
                    cells += 1;
                }
            }
        }

        reset();
        press(230);
        let mode = queue_pop().is_some_and(|e| {
            e.type_ == KEYBOARD_PRESSED && e.symbol == 0xf10a && e.modifiers == MOD_MODESHIFT
        });
        let group_two = pair(31, 0x0040);
        press(224);
        queue_flush();
        let ctrl_base = pair(31, 0x0032);
        release(224);
        queue_flush();
        let restored = pair(31, 0x0040);
        release(230);
        let released_mode = queue_pop().is_some_and(|e| {
            e.type_ == KEYBOARD_RELEASED && e.symbol == 0xf10a && e.modifiers == 0
        });
        if mode && group_two && ctrl_base && restored && released_mode {
            modes |= bit;
        }

        reset();
        press(57);
        release(57);
        queue_flush();
        if pair(51, [0x00c6, 0x00c6, 0x00d6, 0x00d6, 0x00d8, 0x00d8][i]) {
            caps |= bit;
        }

        reset();
        if pair(4, 0x0061) && pair(40, 0x000d) && pair(44, 0x0020) {
            inherited |= bit;
        }
    }
    reset();
    KEYBOARD_LAYOUT.store(original, Ordering::Release);
    KEYBOARD_INITIALIZED.store(false, Ordering::Release);
    (selected, cells, total, modes, caps, inherited)
}

/// Synthetic Caps and Shift controls through the production Wii keyboard FIFO.
///
/// # Safety
/// Call with exclusive keyboard subsystem access before starting its worker.
#[cfg(feature = "dolphin-probe-hooks")]
#[doc(hidden)]
pub unsafe fn dolphin_caps_shift_probe() -> (u8, u8, u8) {
    if KEYBOARD_INITIALIZED.swap(true, Ordering::AcqRel) {
        return (0, 0, 0);
    }
    let original_layout = KEYBOARD_LAYOUT.load(Ordering::Acquire);
    let reset = |layout| {
        KEYBOARD_LAYOUT.store(layout, Ordering::Release);
        reset_scan_state();
        queue_flush();
    };
    let pair = |key, symbol, modifiers| {
        submit_usb_event(USBKEYBOARD_PRESSED, key);
        let down = queue_pop().is_some_and(|e| {
            e.type_ == KEYBOARD_PRESSED
                && e.keycode == key
                && e.symbol == symbol
                && e.modifiers == modifiers
        });
        submit_usb_event(USBKEYBOARD_RELEASED, key);
        let up = queue_pop().is_some_and(|e| {
            e.type_ == KEYBOARD_RELEASED
                && e.keycode == key
                && e.symbol == symbol
                && e.modifiers == modifiers
        });
        down && up
    };
    type CapsShiftCase = (&'static [u8], u8, u16, u16, u8, u16, u16);
    let cases: [CapsShiftCase; 3] = [
        (b"us", 4, 0x61, 0x41, 30, 0x31, 0x21),
        (b"fr", 20, 0x61, 0x41, 16, 0x2c, 0x3f),
        (b"us-dvorak", 5, 0x78, 0x58, 20, 0x27, 0x22),
    ];
    let (mut selected, mut caps_shift, mut controls) = (0, 0, 0);
    for (case, (name, letter, lower, upper, punct, plain, shifted)) in cases.into_iter().enumerate()
    {
        let Some(layout) = layout_from_name(name) else {
            continue;
        };
        let bit = 1 << case;
        selected |= bit;
        reset(layout);
        let normal = pair(letter, lower, 0) && pair(punct, plain, 0);
        submit_usb_event(USBKEYBOARD_PRESSED, 225);
        queue_flush();
        let shift = pair(letter, upper, MOD_SHIFT_L) && pair(punct, shifted, MOD_SHIFT_L);
        submit_usb_event(USBKEYBOARD_RELEASED, 225);
        queue_flush();
        let caps_modifier = pair(57, 0xf105, MOD_CAPSLOCK);
        let caps = pair(letter, upper, MOD_CAPSLOCK) && pair(punct, plain, MOD_CAPSLOCK);
        submit_usb_event(USBKEYBOARD_PRESSED, 225);
        queue_flush();
        let both = MOD_CAPSLOCK | MOD_SHIFT_L;
        if pair(letter, upper, both) {
            caps_shift |= bit;
        }
        let both_punct = pair(punct, shifted, both);
        submit_usb_event(USBKEYBOARD_RELEASED, 225);
        queue_flush();
        if normal
            && shift
            && caps_modifier
            && caps
            && both_punct
            && pair(letter, upper, MOD_CAPSLOCK)
        {
            controls |= bit;
        }
    }
    reset(original_layout);
    KEYBOARD_INITIALIZED.store(false, Ordering::Release);
    (selected, caps_shift, controls)
}
#[cfg(feature = "dolphin-probe-hooks")]
mod uk_probe_vectors;

/// Compare UK overlay rows through the production keyboard FIFO.
///
/// # Safety
/// Call with exclusive keyboard subsystem access before starting its worker.
#[cfg(feature = "dolphin-probe-hooks")]
#[doc(hidden)]
pub unsafe fn dolphin_uk_probe() -> (u8, u8, u8, u8, u8) {
    use probe_fifo::{pair, press, release, reset};

    if KEYBOARD_INITIALIZED.swap(true, Ordering::AcqRel) {
        return (0, 0, 0, 0, 0);
    }
    let original = KEYBOARD_LAYOUT.load(Ordering::Acquire);
    let uk = layout_from_map_contents(b"uk\n");
    let selected = u8::from(uk.is_some())
        | (u8::from(uk.is_some() && uk == layout_from_map_contents(b"uk\r\n")) << 1)
        | (u8::from(layout_from_map_contents(b"gb").is_none()) << 2)
        | (u8::from(layout_from_map_contents(b"UK").is_none()) << 3)
        | (u8::from(layout_from_map_contents(b"uk-nodead").is_none()) << 4);
    KEYBOARD_LAYOUT.store(uk.unwrap_or(0), Ordering::Release);

    let mut cells = 0;
    for (key, groups) in uk_probe_vectors::ROWS {
        for (column, expected) in groups.into_iter().enumerate() {
            reset();
            // UK inherits ordinary US Right Alt. Seed group 2 explicitly to
            // qualify the map data without modeling Right Alt as Mode_switch.
            if column & 2 != 0 {
                ACTIVE_MODIFIERS.store(MOD_MODESHIFT, Ordering::Release);
            }
            if column & 1 != 0 {
                press(225);
                queue_flush();
            }
            cells += u8::from(pair(key, expected));
        }
    }

    let mut alt = 0;
    for (key, mask, bit) in [(226, MOD_META_L, 1), (230, MOD_META_R, 2)] {
        reset();
        press(key);
        let down = queue_pop().is_some_and(|e| {
            e.type_ == KEYBOARD_PRESSED
                && e.keycode == key
                && e.modifiers == mask
                && (key != 230 || e.symbol == KS_ALT_R)
        });
        let group_one = pair(32, 0x0033) && pair(49, 0x0023);
        release(key);
        let up = queue_pop().is_some_and(|e| {
            e.type_ == KEYBOARD_RELEASED
                && e.keycode == key
                && e.modifiers == 0
                && (key != 230 || e.symbol == KS_ALT_R)
        });
        if down && group_one && up && queue_pop().is_none() {
            alt |= bit;
        }
    }
    reset();
    ACTIVE_MODIFIERS.store(MOD_MODESHIFT, Ordering::Release);
    press(224);
    queue_flush();
    let suppressed = pair(32, 0x0033);
    release(224);
    queue_flush();
    if pair(32, 0x00b3) && suppressed {
        alt |= 4;
    }

    // US Right Alt remains the inherited Multi_key when pressed
    // with Shift. Confirm the shared compose behavior, not AltGr.
    reset();
    press(225);
    queue_flush();
    press(230);
    let starts_compose = queue_pop().is_none()
        && ACTIVE_MODIFIERS.load(Ordering::Acquire) == MOD_SHIFT_L | MOD_META_R | MOD_COMPOSE;
    release(230);
    let releases_silently = queue_pop().is_none();
    release(225);
    queue_flush();
    press(53);
    release(53);
    let first_silent = queue_pop().is_none();
    if pair(8, 0x00e8) && starts_compose && releases_silently && first_silent {
        alt |= 8;
    }

    reset();
    ACTIVE_MODIFIERS.store(MOD_MODESHIFT | MOD_CAPSLOCK, Ordering::Release);
    let caps_alone = pair(53, 0x00c0);
    press(225);
    queue_flush();
    let caps_shift = pair(53, 0x00e0);

    reset();
    let plain = pair(4, 0x0061) && pair(47, 0x005b) && pair(40, 0x000d);
    press(57);
    release(57);
    queue_flush();
    let caps_us = pair(4, 0x0041);
    press(225);
    queue_flush();
    let caps_shift_us = pair(4, 0x0041) && pair(47, 0x007b) && pair(40, 0x000d);
    reset();
    KEYBOARD_LAYOUT.store(original, Ordering::Release);
    KEYBOARD_INITIALIZED.store(false, Ordering::Release);
    (
        selected,
        cells,
        alt,
        u8::from(caps_alone) | (u8::from(caps_shift) << 1),
        u8::from(plain) | (u8::from(caps_us && caps_shift_us) << 1),
    )
}

// Shared only by probes with identical FIFO matching and consumption.
#[cfg(feature = "dolphin-probe-hooks")]
mod probe_fifo {
    use super::{
        KEYBOARD_PRESSED, KEYBOARD_RELEASED, USBKEYBOARD_PRESSED, USBKEYBOARD_RELEASED,
        queue_flush, queue_pop, reset_scan_state, submit_usb_event,
    };

    pub(super) fn reset() {
        reset_scan_state();
        queue_flush();
    }

    pub(super) fn press(key: u8) {
        submit_usb_event(USBKEYBOARD_PRESSED, key);
    }

    pub(super) fn release(key: u8) {
        submit_usb_event(USBKEYBOARD_RELEASED, key);
    }

    fn event(kind: i32, key: u8, symbol: u16) -> bool {
        queue_pop().is_some_and(|e| e.type_ == kind && e.keycode == key && e.symbol == symbol)
    }

    pub(super) fn pair(key: u8, symbol: u16) -> bool {
        press(key);
        let down = event(KEYBOARD_PRESSED, key, symbol);
        release(key);
        event(KEYBOARD_RELEASED, key, symbol) && down && queue_pop().is_none()
    }
}

/// Compare exact Dutch nodead selection and overlay through the production FIFO.
///
/// # Safety
/// Call with exclusive keyboard subsystem access before starting its worker.
#[cfg(feature = "dolphin-probe-hooks")]
#[doc(hidden)]
pub unsafe fn dolphin_nl_nodead_probe() -> (bool, u8, bool, bool, bool, bool) {
    use probe_fifo::{pair, press, release, reset};

    if KEYBOARD_INITIALIZED.swap(true, Ordering::AcqRel) {
        return (false, 0, false, false, false, false);
    }
    let original = KEYBOARD_LAYOUT.load(Ordering::Acquire);
    let nl = layout_from_map_contents(b"nl\n");
    let variant = layout_from_map_contents(b"nl-nodead\n");
    let selected = variant.is_some()
        && variant != nl
        && variant == layout_from_map_contents(b"nl-nodead\r\n")
        && layout_from_map_contents(b"nl-nl-nodead").is_none();
    // Baseline intentionally falls back to the Dutch parent, not US.
    KEYBOARD_LAYOUT.store(variant.or(nl).unwrap_or(0), Ordering::Release);

    // Independent oracle: pinned libogc 635e9e02 ukbdmap.c:1065–1070
    // and wskbdutil.c:296–308. C rows expand to these numeric keysyms.
    let mut cells = 0;
    for (key, groups) in [
        (46, [0x00b0, 0x007e, 0x00b8, 0x00b8]),
        (47, [0x0022, 0x005e, 0x0022, 0x005e]),
        (52, [0x0027, 0x0060, 0x0027, 0x0060]),
    ] {
        for (column, symbol) in groups.into_iter().enumerate() {
            reset();
            // Engage Dutch Mode_switch by pressing Right Alt before
            // Shift, which would otherwise select Multi_key.
            if column & 2 != 0 {
                press(230);
                queue_flush();
            }
            if column & 1 != 0 {
                press(225);
                queue_flush();
            }
            let matched = pair(key, symbol);
            let letter = pair(4, if column & 1 == 0 { 0x0061 } else { 0x0041 });
            cells += u8::from(matched && letter);
        }
    }

    reset();
    let group1 = pair(31, 0x0032) && pair(45, 0x002f);
    press(230);
    let mode_down = queue_pop().is_some_and(|e| {
        e.keycode == 230
            && e.type_ == KEYBOARD_PRESSED
            && e.symbol == 0xf10a
            && e.modifiers == MOD_MODESHIFT
    });
    let group2 = pair(31, 0x00b2) && pair(45, 0x005c);
    let mut ctrl = true;
    for key in [224, 228] {
        press(key);
        queue_flush();
        ctrl &= pair(31, 0x0032);
        release(key);
        queue_flush();
        ctrl &= pair(31, 0x00b2);
    }
    press(225);
    queue_flush();
    let shifted_group2 = pair(31, 0x00b2);
    release(225);
    queue_flush();
    release(230);
    let mode_up = queue_pop().is_some_and(|e| {
        e.keycode == 230 && e.type_ == KEYBOARD_RELEASED && e.symbol == 0xf10a && e.modifiers == 0
    });
    let mode = group1 && mode_down && group2 && shifted_group2 && mode_up && pair(31, 0x0032);

    reset();
    press(57);
    release(57);
    queue_flush();
    let caps_only = pair(4, 0x0041) && pair(53, 0x0040);
    press(225);
    queue_flush();
    let caps_and_shift = pair(4, 0x0041) && pair(53, 0x00a7);
    release(225);
    queue_flush();
    press(230);
    queue_flush();
    let caps = caps_only && caps_and_shift && pair(53, 0x00ac) && pair(46, 0x00b8);

    reset();
    KEYBOARD_LAYOUT.store(nl.unwrap_or(0), Ordering::Release);
    press(52);
    release(52);
    let parent_dead = queue_pop().is_none() && pair(4, 0x00e1);
    reset();
    KEYBOARD_LAYOUT.store(original, Ordering::Release);
    KEYBOARD_INITIALIZED.store(false, Ordering::Release);
    (selected, cells, mode, ctrl, caps, parent_dead)
}

/// Deterministic native LED command-state witness over a local device value.
/// No keyboard lifecycle, USB request, or callback is started.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_led_owner_probe() -> u32 {
    use core::cell::Cell;

    let device = |leds| UsbKeyboardDevice {
        connected: true,
        fd: 11,
        interface: 3,
        leds,
        ..UsbKeyboardDevice::new()
    };
    let set = |mask, on| LedChange::Set { mask, on };
    let call = |kbd: &mut UsbKeyboardDevice, change, raw, expected| {
        let seen = Cell::new(false);
        let rc = send_led_report(prepare_led_report(kbd, change), |fd, interface, report| {
            seen.set(
                fd == 11
                    && interface == 3
                    && report.0 == [expected]
                    && (report.0.as_ptr() as usize).is_multiple_of(32),
            );
            raw
        });
        rc == if raw < 0 { -2 } else { 1 } && seen.get() && kbd.leds == expected
    };

    let mut kbd = device(0);
    let failed_set =
        call(&mut kbd, set(2, true), -12, 2) && call(&mut kbd, LedChange::Toggle(2), 0, 0);
    let mut kbd = device(1);
    let failed_toggle = call(&mut kbd, LedChange::Toggle(2), -6, 3)
        && call(&mut kbd, set(4, true), 1, 7)
        && call(&mut kbd, set(1, false), 1, 6);
    let mut kbd = device(2);
    let failed_clear =
        call(&mut kbd, set(2, false), -22, 0) && call(&mut kbd, LedChange::Toggle(2), 1, 2);
    let failure_codes = [-1, -2, -6, -12, -22, i32::MIN].into_iter().all(|raw| {
        let mut kbd = device(0);
        call(&mut kbd, set(1, true), raw, 1) && call(&mut kbd, LedChange::Toggle(1), 0, 0)
    });
    let mut kbd = UsbKeyboardDevice::new();
    let submitted = Cell::new(false);
    let no_owner = send_led_report(prepare_led_report(&mut kbd, set(1, true)), |_, _, _| {
        submitted.set(true);
        0
    }) == -1
        && !submitted.get()
        && kbd.leds == 0;
    let mut kbd = device(0);
    let flash = call(&mut kbd, LedChange::Replace(7), 1, 7)
        && call(&mut kbd, LedChange::Replace(0), -2, 0)
        && call(&mut kbd, LedChange::Toggle(2), 1, 2);
    let mut reset = UsbKeyboardDevice::new();
    let reset = reset.leds == 0 && prepare_led_report(&mut reset, LedChange::Toggle(1)).is_none();

    [
        failed_set,
        failed_toggle,
        failed_clear,
        failure_codes,
        no_owner,
        flash,
        reset,
    ]
    .into_iter()
    .enumerate()
    .fold(0, |mask, (i, pass)| mask | (u32::from(pass) << i))
}
/// Check lock-key request and public FIFO order in a standalone cold guest.
/// The report observer returns an error without opening or using USB.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_lock_dispatch_probe() -> (u64, u8) {
    if KEYBOARD_INITIALIZED.load(Ordering::Acquire)
        || USB_INITIALIZED.load(Ordering::Acquire)
        || USB_CONNECTED.load(Ordering::Acquire)
        || CALLBACK_PRESENT.load(Ordering::Acquire)
        || KBD_THREAD_RUNNING.load(Ordering::Acquire)
        || !EVENT_QUEUE.with_queue(|queue| queue.is_empty())
    {
        return (0, 0);
    }
    let original_layout = KEYBOARD_LAYOUT.load(Ordering::Acquire);
    KEYBOARD_INITIALIZED.store(true, Ordering::Release);
    let mut mask = 0;
    let mut negative_record = true;
    let mut control_preserves_error = true;
    let original_close_status = last_status();
    // An earlier failed automatic report is present before each case.
    const PRIOR_ERROR: i32 = -7;
    // Fixed values from the pinned C host oracle: (key, modifier, LED, symbol).
    // None denotes a momentary Control key, not a lock.
    let caps = (57, 8, Some(1), 0xf105);
    let num = (83, 512, Some(0), 0xf10b);
    let hold = (71, 2048, Some(2), 0xf10c);
    let ctrl = (224, 16, None, 0xf103);
    let cases = [
        (0, [caps, num, hold, ctrl]),
        (2, [caps, num, hold, ctrl]),
        (
            LAYOUT_US_SWAPCTRLCAPS,
            [(57, 16, None, 0xf103), num, hold, (224, 8, Some(1), 0xf105)],
        ),
    ];
    for (layout_index, (layout, entries)) in cases.into_iter().enumerate() {
        KEYBOARD_LAYOUT.store(layout, Ordering::Release);
        for (key_index, (key, modifier, led, symbol)) in entries.into_iter().enumerate() {
            probe_fifo::reset();
            for edge in 0..4 {
                let pressed = edge % 2 == 0;
                let on = edge < 2;
                let expected_modifiers = if led.is_some() && on || led.is_none() && pressed {
                    modifier
                } else {
                    0
                };
                let previous_error = LAST_LOCK_LED_ERROR.swap(PRIOR_ERROR, Ordering::AcqRel);
                let mut reports = 0;
                let mut ordered = true;
                let usb_event = if pressed {
                    USBKEYBOARD_PRESSED
                } else {
                    USBKEYBOARD_RELEASED
                };
                dispatch_usb_event(usb_event, core::hint::black_box(key), |id, value| {
                    reports += 1;
                    ordered &= Some(id) == led
                        && value == on
                        && ACTIVE_MODIFIERS.load(Ordering::Acquire) == expected_modifiers
                        && LAST_LOCK_LED_ERROR.load(Ordering::Acquire) == PRIOR_ERROR
                        && EVENT_QUEUE.with_queue(|queue| queue.is_empty());
                    -22
                });
                let expected = KeyboardEvent {
                    type_: if pressed {
                        KEYBOARD_PRESSED
                    } else {
                        KEYBOARD_RELEASED
                    },
                    modifiers: expected_modifiers,
                    keycode: key,
                    symbol,
                };
                let error = LAST_LOCK_LED_ERROR.swap(previous_error, Ordering::AcqRel);
                if reports > 0 {
                    negative_record &= error == -22;
                }
                if led.is_none() {
                    control_preserves_error &= error == PRIOR_ERROR && reports == 0;
                }
                let actual = queue_pop();
                if ordered
                    && error == if led.is_some() { -22 } else { PRIOR_ERROR }
                    && reports == u8::from(led.is_some())
                    && actual == Some(expected)
                    && queue_pop().is_none()
                {
                    mask |= 1_u64 << (16 * layout_index + 4 * key_index + edge);
                }
            }
        }
    }
    probe_fifo::reset();
    KEYBOARD_LAYOUT.store(0, Ordering::Release);
    let previous_error = LAST_LOCK_LED_ERROR.swap(PRIOR_ERROR, Ordering::AcqRel);
    let mut success_reports = 0;
    dispatch_usb_event(USBKEYBOARD_PRESSED, core::hint::black_box(57), |led, on| {
        success_reports += u8::from(led == 1 && on);
        1
    });
    let positive_preserves_error = LAST_LOCK_LED_ERROR.swap(previous_error, Ordering::AcqRel)
        == PRIOR_ERROR
        && success_reports == 1
        && queue_pop()
            == Some(KeyboardEvent {
                type_: KEYBOARD_PRESSED,
                modifiers: 8,
                keycode: 57,
                symbol: 0xf105,
            })
        && queue_pop().is_none();
    probe_fifo::reset();
    KEYBOARD_LAYOUT.store(original_layout, Ordering::Release);
    KEYBOARD_INITIALIZED.store(false, Ordering::Release);
    let diagnostics = [
        negative_record,
        control_preserves_error,
        positive_preserves_error,
        last_status() == original_close_status,
    ]
    .into_iter()
    .enumerate()
    .fold(0, |bits, (i, pass)| bits | (u8::from(pass) << i));
    (mask, diagnostics)
}

#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
mod probe_stdin {
    use super::*;

    static BYTE: AtomicU8 = AtomicU8::new(0xa5);
    static CALLS: AtomicU8 = AtomicU8::new(0);
    unsafe extern "C" fn capture(byte: c_char) {
        BYTE.store(byte, Ordering::Release);
        CALLS.fetch_add(1, Ordering::AcqRel);
    }

    pub(super) fn check(usb_kind: i32, key: u8, modifiers: u16, symbol: u16) -> bool {
        let expected = KeyboardEvent {
            type_: if usb_kind == USBKEYBOARD_PRESSED {
                KEYBOARD_PRESSED
            } else {
                KEYBOARD_RELEASED
            },
            modifiers,
            keycode: key,
            symbol,
        };
        check_projection(usb_kind, key, Some(expected))
    }

    pub(super) fn check_absent(usb_kind: i32, key: u8, modifiers: u16) -> bool {
        check_projection(usb_kind, key, None)
            && ACTIVE_MODIFIERS.load(Ordering::Acquire) == modifiers
    }

    fn check_projection(usb_kind: i32, key: u8, expected: Option<KeyboardEvent>) -> bool {
        BYTE.store(0xa5, Ordering::Release);
        CALLS.store(0, Ordering::Release);
        dispatch_usb_event(usb_kind, core::hint::black_box(key), |_, _| 1);
        let event_matches = EVENT_QUEUE.with_queue(|q| match expected {
            Some(event) => q.len() == 1 && q.front() == Some(&event),
            None => q.is_empty(),
        });
        let pressed = expected.is_some() && usb_kind == USBKEYBOARD_PRESSED;
        let symbol = expected.map_or(0, |event| event.symbol);
        pump_stdin_event();
        let buffered = STDIN_KEY_QUEUE.with_queue(|q| q.len());
        let mut byte = 0xa5u8 as c_char;
        // A no-byte release must not enter the blocking reader.
        let count = if buffered == 1 {
            unsafe {
                keyboard_stdin_read(core::ptr::null_mut(), core::ptr::null_mut(), &mut byte, 1)
            }
        } else {
            0
        };
        let byte_matches = if pressed {
            buffered == 1
                && count == 1
                && byte as u8 == symbol as u8
                && BYTE.load(Ordering::Acquire) == symbol as u8
                && CALLS.load(Ordering::Acquire) == 1
        } else {
            buffered == 0
                && count == 0
                && byte as u8 == 0xa5
                && BYTE.load(Ordering::Acquire) == 0xa5
                && CALLS.load(Ordering::Acquire) == 0
        };
        let fifo_drained = EVENT_QUEUE.with_queue(|q| q.is_empty());
        let stdin_drained = STDIN_KEY_QUEUE.with_queue(|q| q.is_empty());
        if !fifo_drained || !stdin_drained {
            queue_flush();
            stdin_key_clear();
        }
        event_matches && byte_matches && fifo_drained && stdin_drained
    }

    pub(super) fn run(witness: impl FnOnce() -> [u16; 3]) -> (u16, u16, u16, bool) {
        if KEYBOARD_INITIALIZED.load(Ordering::Acquire)
            || USB_INITIALIZED.load(Ordering::Acquire)
            || USB_CONNECTED.load(Ordering::Acquire)
            || CALLBACK_PRESENT.load(Ordering::Acquire)
            || KBD_THREAD_RUNNING.load(Ordering::Acquire)
            || unsafe { core::ptr::addr_of!(KEYBOARD_CALLBACK).read() }.is_some()
            || !EVENT_QUEUE.with_queue(|q| q.is_empty())
            || !STDIN_KEY_QUEUE.with_queue(|q| q.is_empty())
        {
            return (0, 0, 0, false);
        }
        let original_layout = KEYBOARD_LAYOUT.load(Ordering::Acquire);
        KEYBOARD_INITIALIZED.store(true, Ordering::Release);
        unsafe { KEYBOARD_CALLBACK = Some(capture) };
        let counts = witness();
        let clean = EVENT_QUEUE.with_queue(|q| q.is_empty())
            && STDIN_KEY_QUEUE.with_queue(|q| q.is_empty());
        unsafe { KEYBOARD_CALLBACK = None };
        probe_fifo::reset();
        stdin_key_clear();
        KEYBOARD_LAYOUT.store(original_layout, Ordering::Release);
        KEYBOARD_INITIALIZED.store(false, Ordering::Release);
        (counts[0], counts[1], counts[2], clean)
    }
}

/// Check ordinary unmapped usages and their real FIFO and stdin projection.
/// The cold standalone guest uses inert report and read observers, with no USB.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_unmapped_usage_probe() -> (u16, u16, u16, bool) {
    probe_stdin::run(|| {
        let mut counts = [0_u16; 3];
        let mut edge = |kind, key, modifiers, symbol| {
            let category = if (104..=115).contains(&key) {
                usize::from(kind == USBKEYBOARD_RELEASED)
            } else {
                2
            };
            counts[category] += u16::from(probe_stdin::check(kind, key, modifiers, symbol));
        };
        for (layout, printable) in [(0, 0x61), (LAYOUT_LT, 0x61), (2, 0x71)] {
            probe_fifo::reset();
            KEYBOARD_LAYOUT.store(layout, Ordering::Release);
            for modifiers in [0, MOD_SHIFT_L, MOD_CAPSLOCK, MOD_CONTROL_L] {
                let held_key = match modifiers {
                    MOD_CAPSLOCK => Some((57, 0xf105, true)),
                    MOD_CONTROL_L => Some((224, 0xf103, false)),
                    _ => None,
                };
                if let Some((key, symbol, toggle)) = held_key {
                    edge(USBKEYBOARD_PRESSED, key, modifiers, symbol);
                    if toggle {
                        edge(USBKEYBOARD_RELEASED, key, modifiers, symbol);
                    }
                }
                for key in 104..=115 {
                    let release_modifiers = if modifiers == MOD_SHIFT_L {
                        edge(USBKEYBOARD_PRESSED, 225, MOD_SHIFT_L, 0xf101);
                        edge(USBKEYBOARD_PRESSED, key, MOD_SHIFT_L, 0xf500);
                        edge(USBKEYBOARD_RELEASED, 225, 0, 0xf101);
                        0
                    } else {
                        edge(USBKEYBOARD_PRESSED, key, modifiers, 0xf500);
                        modifiers
                    };
                    edge(USBKEYBOARD_RELEASED, key, release_modifiers, 0xf500);
                }
                if let Some((key, symbol, toggle)) = held_key {
                    if toggle {
                        edge(USBKEYBOARD_PRESSED, key, 0, symbol);
                    }
                    edge(USBKEYBOARD_RELEASED, key, 0, symbol);
                }
            }
            for (key, symbol) in [(69, 0xf30b), (116, 0xf393), (120, 0xf500), (4, printable)] {
                edge(USBKEYBOARD_PRESSED, key, 0, symbol);
                edge(USBKEYBOARD_RELEASED, key, 0, symbol);
            }
        }
        probe_fifo::reset();
        KEYBOARD_LAYOUT.store(LAYOUT_FR_APPLE, Ordering::Release);
        edge(USBKEYBOARD_PRESSED, 103, 0, 0xf23d);
        edge(USBKEYBOARD_RELEASED, 103, 0, 0xf23d);
        counts
    })
}

/// Check Japanese ordinary event symbols and their real FIFO and stdin bytes.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_japanese_symbols_probe() -> (u16, u16, u16, bool) {
    probe_stdin::run(|| {
        let keys = [
            (53, 0xf112, 0xf112),
            (135, 0xf113, 0xf113),
            (136, 0x005c, 0x005f),
            (137, 0xf115, 0xf115),
            (138, 0xf116, 0xf116),
            (139, 0x005c, 0x007c),
        ];
        let mut counts = [0_u16; 3];
        let mut edge = |kind, key, modifiers, symbol, japanese| {
            let target = japanese && (key == 53 || (135..=139).contains(&key));
            let category = if target {
                usize::from(kind == USBKEYBOARD_RELEASED)
            } else {
                2
            };
            counts[category] += u16::from(probe_stdin::check(kind, key, modifiers, symbol));
        };
        const PRESS: i32 = USBKEYBOARD_PRESSED;
        const RELEASE: i32 = USBKEYBOARD_RELEASED;
        for (layout, caps, ctrl) in [(6, 57, 224), (LAYOUT_JP_SWAPCTRLCAPS, 224, 57)] {
            probe_fifo::reset();
            KEYBOARD_LAYOUT.store(layout, Ordering::Release);
            for modifiers in [0, MOD_SHIFT_L, MOD_CAPSLOCK, MOD_CONTROL_L] {
                let held = match modifiers {
                    MOD_CAPSLOCK => Some((caps, 0xf105, true)),
                    MOD_CONTROL_L => Some((ctrl, 0xf103, false)),
                    _ => None,
                };
                if let Some((key, symbol, toggle)) = held {
                    edge(PRESS, key, modifiers, symbol, true);
                    if toggle {
                        edge(RELEASE, key, modifiers, symbol, true);
                    }
                }
                for (key, plain, shifted) in keys {
                    if modifiers == MOD_SHIFT_L {
                        edge(PRESS, 225, MOD_SHIFT_L, 0xf101, true);
                        edge(PRESS, key, MOD_SHIFT_L, shifted, true);
                        edge(RELEASE, 225, 0, 0xf101, true);
                        edge(RELEASE, key, 0, shifted, true);
                    } else {
                        edge(PRESS, key, modifiers, plain, true);
                        edge(RELEASE, key, modifiers, plain, true);
                    }
                }
                if let Some((key, symbol, toggle)) = held {
                    if toggle {
                        edge(PRESS, key, 0, symbol, true);
                    }
                    edge(RELEASE, key, 0, symbol, true);
                }
            }
            for (key, symbol) in [
                (39, 0x0030),
                (52, 0x003a),
                (54, 0x002c),
                (104, 0xf500),
                (120, 0xf500),
            ] {
                edge(PRESS, key, 0, symbol, true);
                edge(RELEASE, key, 0, symbol, true);
            }
        }
        for (layout, key, plain, shifted) in
            [(0, 53, 0x0060, 0x007e), (LAYOUT_BR, 136, 0x002f, 0x003f)]
        {
            probe_fifo::reset();
            KEYBOARD_LAYOUT.store(layout, Ordering::Release);
            edge(PRESS, key, 0, plain, false);
            edge(RELEASE, key, 0, plain, false);
            edge(PRESS, 225, MOD_SHIFT_L, 0xf101, false);
            edge(PRESS, key, MOD_SHIFT_L, shifted, false);
            edge(RELEASE, 225, 0, 0xf101, false);
            edge(RELEASE, key, 0, shifted, false);
        }
        counts
    })
}

/// Check German Caps projection through the cold event FIFO and stdin reader.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_german_caps_probe() -> (u16, u16, u16, bool) {
    probe_stdin::run(|| {
        let mut counts = [0; 3];
        for layout in [1, LAYOUT_DE_NODEAD] {
            probe_fifo::reset();
            KEYBOARD_LAYOUT.store(layout, Ordering::Release);
            for (key, lower, upper) in [
                (47, 0x00fc, 0x00dc),
                (51, 0x00f6, 0x00d6),
                (52, 0x00e4, 0x00c4),
            ] {
                probe_caps_matrix(&mut counts, key, true, |caps, shift, _| {
                    if caps || shift { upper } else { lower }
                });
            }
            for (key, symbol) in [
                (4, 0x0041),
                (45, 0x00df),
                (49, 0x0023),
                (50, 0x0023),
                (54, 0x002c),
                (58, 0xf340),
                (100, 0x003c),
                (104, 0xf500),
                (120, 0xf500),
            ] {
                probe_caps_case(&mut counts, key, symbol, true, false, 0, false);
            }
        }
        counts
    })
}

/// Check Italian accent-row Caps projection in the cold FIFO and stdin reader.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_italian_caps_probe() -> (u16, u16, u16, bool) {
    probe_stdin::run(|| {
        let mut counts = [0; 3];
        probe_fifo::reset();
        KEYBOARD_LAYOUT.store(4, Ordering::Release);
        // Pinned wscons normal/shift/Caps/Caps+Shift, then the AltGr equivalents.
        for (key, tested, columns) in [
            (46, true, [0xec, 0x5e, 0xcc, 0x5e, 0xec, 0x5e, 0xcc, 0x5e]),
            (49, true, [0xf9, 0xa7, 0xd9, 0xa7, 0xf9, 0xa7, 0xd9, 0xa7]),
            (50, true, [0xf9, 0xa7, 0xd9, 0xa7, 0xf9, 0xa7, 0xd9, 0xa7]),
            (45, false, [0x27, 0x3f, 0x27, 0x3f, 0x27, 0x3f, 0x27, 0x3f]),
            (47, false, [0xe8, 0xe9, 0xc8, 0xe9, 0x7b, 0x5b, 0x7b, 0x5b]),
            (48, false, [0x2b, 0x2a, 0x2b, 0x2a, 0x7d, 0x5d, 0x7d, 0x5d]),
            (51, false, [0xf2, 0xc7, 0xd2, 0xc7, 0x40, 0x40, 0x40, 0x40]),
            (52, false, [0xe0, 0xb0, 0xc0, 0xb0, 0x23, 0x23, 0x23, 0x23]),
            (53, false, [0x5c, 0x7c, 0x5c, 0x7c, 0x5c, 0x7c, 0x5c, 0x7c]),
        ] {
            probe_caps_matrix(&mut counts, key, tested, |caps, shift, altgr| {
                columns[usize::from(altgr) * 4 + usize::from(caps) * 2 + usize::from(shift)]
            });
        }
        counts
    })
}

#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
fn probe_caps_matrix(
    counts: &mut [u16; 3],
    key: u8,
    tested: bool,
    expected: impl Fn(bool, bool, bool) -> u16,
) {
    for caps in [false, true] {
        for shift in [false, true] {
            for mode in [0, MOD_MODESHIFT, MOD_MODESHIFT | MOD_CONTROL_L] {
                let symbol = expected(caps, shift, mode == MOD_MODESHIFT);
                probe_caps_case(counts, key, symbol, caps, shift, mode, tested);
            }
        }
    }
}

#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
fn probe_caps_case(
    counts: &mut [u16; 3],
    key: u8,
    symbol: u16,
    caps: bool,
    shift: bool,
    mode: u16,
    tested: bool,
) {
    const P: i32 = USBKEYBOARD_PRESSED;
    const R: i32 = USBKEYBOARD_RELEASED;
    let start = [
        (caps, 57, MOD_CAPSLOCK, 0xf105),
        (mode & MOD_CONTROL_L != 0, 224, MOD_CONTROL_L, 0xf103),
        (mode & MOD_MODESHIFT != 0, 230, MOD_MODESHIFT, 0xf10a),
        (shift, 225, MOD_SHIFT_L, 0xf101),
    ];
    let mut active = 0;
    for (enabled, modifier, flags, code) in start {
        if enabled {
            active |= flags;
            counts[2] += u16::from(probe_stdin::check(P, modifier, active, code));
            if modifier == 57 {
                counts[2] += u16::from(probe_stdin::check(R, modifier, active, code));
            }
        }
    }
    counts[if tested { 0 } else { 2 }] += u16::from(probe_stdin::check(P, key, active, symbol));
    for (enabled, modifier, flags, code) in start.into_iter().rev() {
        if enabled {
            active &= !flags;
            if modifier == 57 {
                counts[2] += u16::from(probe_stdin::check(P, modifier, active, code));
            }
            counts[2] += u16::from(probe_stdin::check(R, modifier, active, code));
        }
    }
    counts[if tested { 1 } else { 2 }] += u16::from(probe_stdin::check(R, key, active, symbol));
}

/// Check English unmapped key events and their actual stdin bytes.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_english_void_probe() -> (u16, u16, u16, u16, bool) {
    const P: i32 = USBKEYBOARD_PRESSED;
    const R: i32 = USBKEYBOARD_RELEASED;
    const NAMES: &[(&[u8], u8)] = &[
        (b"us\r\n", 0),
        (b"uk\r\n", LAYOUT_UK),
        (b"us-swapctrlcaps\r\n", LAYOUT_US_SWAPCTRLCAPS),
        (b"us-dvorak\r\n", LAYOUT_US_DVORAK),
        (b"us-swapctrlcaps-dvorak\r\n", LAYOUT_US_DVORAK_SWAPCTRLCAPS),
        (b"us-iopener\r\n", LAYOUT_US_IOPENER),
        (
            b"us-swapctrlcaps-iopener\r\n",
            LAYOUT_US_IOPENER_SWAPCTRLCAPS,
        ),
    ];
    let mut compose = 0;
    let (press, release, controls, clean) = probe_stdin::run(|| {
        let mut counts = [0; 3];
        for &(name, layout) in NAMES {
            probe_fifo::reset();
            counts[2] += u16::from(layout_from_map_contents(name) == Some(layout));
            KEYBOARD_LAYOUT.store(layout, Ordering::Release);
            for key in [102, 103] {
                counts[0] += u16::from(probe_stdin::check(P, key, 0, KS_VOID_SYMBOL));
                counts[1] += u16::from(probe_stdin::check(R, key, 0, KS_VOID_SYMBOL));
                counts[2] += u16::from(probe_stdin::check(P, 225, MOD_SHIFT_L, KS_SHIFT_L));
                counts[0] += u16::from(probe_stdin::check(P, key, MOD_SHIFT_L, KS_VOID_SYMBOL));
                counts[2] += u16::from(probe_stdin::check(R, 225, 0, KS_SHIFT_L));
                counts[1] += u16::from(probe_stdin::check(R, key, 0, KS_VOID_SYMBOL));
                for shift_first in [false, true] {
                    compose += probe_english_void_compose(key, shift_first);
                }
            }
            if layout == LAYOUT_UK {
                for (edge, key, flags, symbol) in [
                    (P, 100, 0, 0x5c),
                    (R, 100, 0, 0x5c),
                    (P, 225, MOD_SHIFT_L, KS_SHIFT_L),
                    (P, 100, MOD_SHIFT_L, 0x7c),
                    (R, 225, 0, KS_SHIFT_L),
                    (R, 100, 0, 0x7c),
                ] {
                    counts[2] += u16::from(probe_stdin::check(edge, key, flags, symbol));
                }
            }
        }
        counts
    });
    (press, release, controls, compose, clean)
}

#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
fn probe_english_void_compose(key: u8, shift_first: bool) -> u16 {
    const P: i32 = USBKEYBOARD_PRESSED;
    const R: i32 = USBKEYBOARD_RELEASED;
    let mut score = u16::from(probe_stdin::check(P, 225, MOD_SHIFT_L, KS_SHIFT_L));
    score += u16::from(probe_stdin::check_absent(
        P,
        230,
        MOD_SHIFT_L | MOD_META_R | MOD_COMPOSE,
    ));
    if shift_first {
        score += u16::from(probe_stdin::check(
            R,
            225,
            MOD_META_R | MOD_COMPOSE,
            KS_SHIFT_L,
        ));
        score += u16::from(probe_stdin::check_absent(R, 230, MOD_COMPOSE));
    } else {
        score += u16::from(probe_stdin::check_absent(R, 230, MOD_SHIFT_L | MOD_COMPOSE));
        score += u16::from(probe_stdin::check(R, 225, MOD_COMPOSE, KS_SHIFT_L));
    }
    // Maintain Rust's intentional consumed-release policy. Then compare the
    // failure and the returned-to-idle ordinary events through the real reader.
    score += u16::from(probe_stdin::check_absent(P, key, MOD_COMPOSE));
    score += u16::from(probe_stdin::check_absent(R, key, MOD_COMPOSE));
    let recovered_letter = match KEYBOARD_LAYOUT.load(Ordering::Acquire) {
        LAYOUT_US_DVORAK | LAYOUT_US_DVORAK_SWAPCTRLCAPS => 0x78,
        _ => 0x62,
    };
    for (edge, usage, symbol) in [
        (P, key, KS_VOID_SYMBOL),
        (R, key, KS_VOID_SYMBOL),
        (P, 5, recovered_letter),
        (R, 5, recovered_letter),
        (P, key, KS_VOID_SYMBOL),
        (R, key, KS_VOID_SYMBOL),
    ] {
        score += u16::from(probe_stdin::check(edge, usage, 0, symbol));
    }
    score
}

/// Check the English US-family ISO usage when its pinned row is absent.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_us_iso_void_probe() -> (u16, u16, u16, u16, bool) {
    const P: i32 = USBKEYBOARD_PRESSED;
    const R: i32 = USBKEYBOARD_RELEASED;
    let mut compose = 0;
    let (press, release, controls, clean) = probe_stdin::run(|| {
        let mut counts = [0; 3];
        for layout in [
            0,
            LAYOUT_US_SWAPCTRLCAPS,
            LAYOUT_US_DVORAK,
            LAYOUT_US_DVORAK_SWAPCTRLCAPS,
            LAYOUT_US_IOPENER,
            LAYOUT_US_IOPENER_SWAPCTRLCAPS,
        ] {
            probe_fifo::reset();
            KEYBOARD_LAYOUT.store(layout, Ordering::Release);
            counts[0] += u16::from(probe_stdin::check(P, 100, 0, KS_VOID_SYMBOL));
            counts[1] += u16::from(probe_stdin::check(R, 100, 0, KS_VOID_SYMBOL));
            counts[2] += u16::from(probe_stdin::check(P, 225, MOD_SHIFT_L, KS_SHIFT_L));
            counts[0] += u16::from(probe_stdin::check(P, 100, MOD_SHIFT_L, KS_VOID_SYMBOL));
            counts[2] += u16::from(probe_stdin::check(R, 225, 0, KS_SHIFT_L));
            counts[1] += u16::from(probe_stdin::check(R, 100, 0, KS_VOID_SYMBOL));
            for shift_first in [false, true] {
                compose += probe_english_void_compose(100, shift_first);
            }
        }
        counts
    });
    (press, release, controls, compose, clean)
}

/// Check absent English ranges through the real report transition entry.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_english_scan_void_probe() -> (u16, u16, u16, u16, bool) {
    const P: i32 = USBKEYBOARD_PRESSED;
    const R: i32 = USBKEYBOARD_RELEASED;
    let mut compose = 0;
    let (press, release, controls, clean) = probe_stdin::run(|| {
        let mut counts = [0; 3];
        for layout in [
            0,
            LAYOUT_UK,
            LAYOUT_US_SWAPCTRLCAPS,
            LAYOUT_US_DVORAK,
            LAYOUT_US_DVORAK_SWAPCTRLCAPS,
            LAYOUT_US_IOPENER,
            LAYOUT_US_IOPENER_SWAPCTRLCAPS,
        ] {
            probe_fifo::reset();
            KEYBOARD_LAYOUT.store(layout, Ordering::Release);
            for key in (130..=223).chain(232..=255) {
                let mut previous = ScanSnapshot::default();
                let mut entered = [0; 6];
                let position = usize::from(key) % entered.len();
                entered[position] = key;
                counts[0] += probe_scan_projection(
                    &mut previous,
                    0,
                    entered,
                    &[(P, key, 0, Some(KS_VOID_SYMBOL))],
                );
                let mut moved = [0; 6];
                moved[(position + 1) % entered.len()] = key;
                counts[2] += probe_scan_projection(
                    &mut previous,
                    2,
                    moved,
                    &[(P, 225, MOD_SHIFT_L, Some(KS_SHIFT_L))],
                );
                let released = probe_scan_projection_mask(
                    &mut previous,
                    0,
                    [0; 6],
                    &[
                        (R, 225, 0, Some(KS_SHIFT_L)),
                        (R, key, 0, Some(KS_VOID_SYMBOL)),
                    ],
                );
                counts[2] += u16::from(released & 1 != 0);
                counts[1] += u16::from(released & 2 != 0);
            }
            for key in [130, 255] {
                for shift_first in [false, true] {
                    compose += probe_english_scan_void_compose(key, shift_first);
                }
            }
        }
        probe_fifo::reset();
        KEYBOARD_LAYOUT.store(0, Ordering::Release);
        let mut previous = ScanSnapshot::default();
        counts[2] += probe_scan_projection(
            &mut previous,
            0,
            [4, 5, 0, 0, 0, 0],
            &[(P, 4, 0, Some(0x61)), (P, 5, 0, Some(0x62))],
        );
        counts[2] += probe_scan_projection(
            &mut previous,
            1,
            [6, 7, 0, 0, 0, 0],
            &[
                (P, 224, MOD_CONTROL_L, Some(KS_CONTROL_L)),
                (R, 4, MOD_CONTROL_L, Some(0x61)),
                (P, 6, MOD_CONTROL_L, Some(0x63)),
                (R, 5, MOD_CONTROL_L, Some(0x62)),
                (P, 7, MOD_CONTROL_L, Some(0x64)),
            ],
        );
        counts[2] += probe_scan_projection(
            &mut previous,
            0,
            [0; 6],
            &[
                (R, 224, 0, Some(KS_CONTROL_L)),
                (R, 6, 0, Some(0x63)),
                (R, 7, 0, Some(0x64)),
            ],
        );
        counts
    });
    (press, release, controls, compose, clean)
}

#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
type EnglishScanEdge = (i32, u8, u16, Option<u16>);

#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
fn probe_scan_projection(
    previous: &mut ScanSnapshot,
    modifiers: u16,
    keycodes: [u8; 6],
    expected: &[EnglishScanEdge],
) -> u16 {
    probe_scan_projection_mask(previous, modifiers, keycodes, expected).count_ones() as u16
}

#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
fn probe_scan_projection_mask(
    previous: &mut ScanSnapshot,
    modifiers: u16,
    keycodes: [u8; 6],
    expected: &[EnglishScanEdge],
) -> u8 {
    let next = ScanSnapshot {
        modifiers,
        keycodes,
    };
    let (mut i, mut checked) = (0, 0);
    let accepted = emit_scan_transitions(*previous, next, |edge, key| {
        if let Some(&(wanted_edge, wanted_key, flags, symbol)) = expected.get(i) {
            let passed = match symbol {
                Some(symbol) => probe_stdin::check(edge, key, flags, symbol),
                None => probe_stdin::check_absent(edge, key, flags),
            };
            if wanted_edge == edge && wanted_key == key && passed {
                checked |= 1 << i;
            }
        } else {
            let _ = probe_stdin::check_absent(edge, key, 0);
        }
        i += 1;
    });
    if accepted {
        *previous = next;
    }
    if accepted && i == expected.len() {
        checked
    } else {
        0
    }
}

#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
fn probe_english_scan_void_compose(key: u8, shift_first: bool) -> u16 {
    const P: i32 = USBKEYBOARD_PRESSED;
    const R: i32 = USBKEYBOARD_RELEASED;
    let mut previous = ScanSnapshot::default();
    let mut score = 0;
    let selected = match KEYBOARD_LAYOUT.load(Ordering::Acquire) {
        LAYOUT_US_DVORAK | LAYOUT_US_DVORAK_SWAPCTRLCAPS => 0x78,
        _ => 0x62,
    };
    let (retained, first_release, second_release) = if shift_first {
        (
            0x40,
            (R, 225, MOD_META_R | MOD_COMPOSE, Some(KS_SHIFT_L)),
            (R, 230, MOD_COMPOSE, None),
        )
    } else {
        (
            2,
            (R, 230, MOD_SHIFT_L | MOD_COMPOSE, None),
            (R, 225, MOD_COMPOSE, Some(KS_SHIFT_L)),
        )
    };
    for (flags, usage, expected) in [
        (2, 0, (P, 225, MOD_SHIFT_L, Some(KS_SHIFT_L))),
        (
            0x42,
            0,
            (P, 230, MOD_SHIFT_L | MOD_META_R | MOD_COMPOSE, None),
        ),
        (retained, 0, first_release),
        (0, 0, second_release),
        (0, key, (P, key, MOD_COMPOSE, None)),
        (0, 0, (R, key, MOD_COMPOSE, None)),
        (0, key, (P, key, 0, Some(KS_VOID_SYMBOL))),
        (0, 0, (R, key, 0, Some(KS_VOID_SYMBOL))),
        (0, 5, (P, 5, 0, Some(selected))),
        (0, 0, (R, 5, 0, Some(selected))),
        (0, key, (P, key, 0, Some(KS_VOID_SYMBOL))),
        (0, 0, (R, key, 0, Some(KS_VOID_SYMBOL))),
    ] {
        score += probe_scan_projection(&mut previous, flags, [usage, 0, 0, 0, 0, 0], &[expected]);
    }
    score
}

/// Verify English press identity through well-formed boot-report transitions.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_english_held_identity_probe() -> (u16, u16, u16, bool) {
    probe_stdin::run(|| {
        let mut counts = [0; 3];
        for &(layout, scenarios) in english_held_identity_probe_data::HELD_IDENTITY_CASES {
            for &frames in scenarios {
                probe_fifo::reset();
                KEYBOARD_LAYOUT.store(layout, Ordering::Release);
                let mut previous = ScanSnapshot::default();
                for &(modifiers, keycodes, expected) in frames {
                    if expected.is_empty() {
                        // The shared mask adapter encodes zero events and a
                        // failed scan as zero. Check shape explicitly here.
                        let next = ScanSnapshot {
                            modifiers,
                            keycodes,
                        };
                        let mut unexpected = false;
                        if emit_scan_transitions(previous, next, |_, _| unexpected = true)
                            && !unexpected
                        {
                            previous = next;
                            counts[0] += 1;
                        }
                        continue;
                    }
                    let checked =
                        probe_scan_projection_mask(&mut previous, modifiers, keycodes, expected);
                    for (index, (edge, _, _, _)) in expected.iter().enumerate() {
                        if checked & (1 << index) != 0 {
                            let bucket = if *edge == USBKEYBOARD_PRESSED { 1 } else { 2 };
                            counts[bucket] += 1;
                        }
                    }
                    if checked.count_ones() as usize == expected.len() {
                        counts[0] += 1;
                    }
                }
            }
        }
        counts
    })
}

#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
type HeldIdentityFrame = (u16, [u8; 6], &'static [EnglishScanEdge]);

#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
mod english_held_identity_probe_data;

/// Cold keyboard-open result projection over inert typed USB results.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_open_result_probe() -> u32 {
    let failed = [-1, -2, -6, -12, -22, i32::MIN].into_iter().all(|raw| {
        let provider = usb::ErrorCode::new(core::hint::black_box(raw));
        keyboard_list_for_open(Err(provider)) == Err(-2) && provider.raw() == raw
    });
    let empty = keyboard_list_for_open(Ok(0)) == Ok(0);
    let counts = [1, 3, 8]
        .into_iter()
        .all(|count| keyboard_list_for_open(Ok(core::hint::black_box(count))) == Ok(count));
    let other_status = keyboard_list_for_open(Err(usb::ErrorCode::new(1))) == Err(1);
    [failed, empty, counts, other_status]
        .into_iter()
        .enumerate()
        .fold(0, |mask, (i, pass)| mask | (u32::from(pass) << i))
}

#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub fn dolphin_keyboard_init_provider_probe() -> u32 {
    let gates = [
        keyboard_init_provider_gate(IPC_OK).is_ok(),
        keyboard_init_provider_gate(-22) == Err(-1),
        [-1, -2, -4, -5, -8, i32::MIN]
            .into_iter()
            .all(|status| keyboard_init_provider_gate(core::hint::black_box(status)) == Err(-1)),
        keyboard_init_provider_gate(7) == Err(-1),
    ];
    gates
        .into_iter()
        .enumerate()
        .fold(0, |mask, (bit, pass)| mask | (u32::from(pass) << bit))
}

// Transient opt-in test source only. Use a dedicated no-worker Wii guest.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
mod configured_map_private_probe {
    use super::*;
    use core::ffi::CStr;
    use core::sync::atomic::{AtomicU32, AtomicUsize};
    use ogc_sysbase::{Devoptab, O_RDONLY, Reent, Stat};

    struct Case {
        prefix: &'static [u8],
        declared: i64,
        readable: usize,
        stat_error: bool,
        layout: u8,
        order: u32,
    }

    impl Case {
        const fn complete(prefix: &'static [u8], layout: u8) -> Self {
            Self::new(
                prefix,
                prefix.len() as i64,
                prefix.len(),
                false,
                layout,
                0x1234,
            )
        }
        const fn new(
            prefix: &'static [u8],
            declared: i64,
            readable: usize,
            stat_error: bool,
            layout: u8,
            order: u32,
        ) -> Self {
            Self {
                prefix,
                declared,
                readable,
                stat_error,
                layout,
                order,
            }
        }
    }

    const CASES: [Case; 15] = [
        Case::complete(b"us\n", 0),
        Case::complete(b"uk\r\n", LAYOUT_UK),
        Case::complete(b"us-swapctrlcaps\n", LAYOUT_US_SWAPCTRLCAPS),
        Case::complete(b"us-dvorak\n", LAYOUT_US_DVORAK),
        Case::complete(b"us-swapctrlcaps-dvorak\n", LAYOUT_US_DVORAK_SWAPCTRLCAPS),
        Case::complete(b"us-iopener\n", LAYOUT_US_IOPENER),
        Case::complete(b"us-swapctrlcaps-iopener\n", LAYOUT_US_IOPENER_SWAPCTRLCAPS),
        Case::new(b"uk", 2, 2, false, LAYOUT_UK, 0x1234),
        Case::new(b"uk\n", 63, 63, false, LAYOUT_UK, 0x1234),
        Case::new(b"", 0, 0, false, 0, 0x1245),
        Case::new(b"u", 1, 1, false, 0, 0x12345),
        Case::new(b"uk\n", 64, 64, false, 0, 0x1245),
        Case::new(b"uk\n", 80, 3, false, 0, 0x1245),
        Case::new(b"uk\n", 12, 3, false, 0, 0x12345),
        Case::new(b"uk\n", 3, 3, true, 0, 0x1245),
    ];

    #[repr(C)]
    struct Handle {
        case: usize,
        open: bool,
    }

    static CASE: AtomicUsize = AtomicUsize::new(0);
    static FILE: AtomicUsize = AtomicUsize::new(0);
    static REQUEST: AtomicUsize = AtomicUsize::new(0);
    static TRACE: AtomicU32 = AtomicU32::new(0);
    static mut PROVIDER: core::mem::MaybeUninit<Devoptab> = core::mem::MaybeUninit::uninit();

    fn step(value: u32) {
        // This standalone fixture starts no worker and invokes callbacks serially.
        let old = TRACE.load(Ordering::Acquire);
        TRACE.store((old << 4) | value, Ordering::Release);
    }

    unsafe fn case_at(file: *mut c_void) -> &'static Case {
        assert_eq!(FILE.load(Ordering::Acquire), file as usize);
        let handle = unsafe { &*file.cast::<Handle>() };
        assert!(handle.open);
        &CASES[handle.case]
    }

    unsafe extern "C" fn open(
        _: *mut Reent,
        file: *mut c_void,
        path: *const c_char,
        flags: i32,
        _: i32,
    ) -> i32 {
        assert_eq!(flags, O_RDONLY);
        assert_eq!(unsafe { CStr::from_ptr(path) }, c"/wiikbd.map");
        assert_eq!(FILE.swap(file as usize, Ordering::AcqRel), 0);
        // DeviceFile allocated aligned storage for exactly one Handle.
        unsafe {
            file.cast::<Handle>().write(Handle {
                case: CASE.load(Ordering::Acquire),
                open: true,
            })
        };
        step(1);
        0
    }

    unsafe extern "C" fn stat(r: *mut Reent, file: *mut c_void, out: *mut c_void) -> i32 {
        let item = unsafe { case_at(file) };
        step(2);
        if item.stat_error {
            unsafe { ogc_sysbase::set_reent_errno(r, 5) };
            return -1;
        }
        let value = Stat {
            st_size: item.declared,
            ..Stat::default()
        };
        // The ABI supplies writable storage for a target Stat.
        unsafe { out.cast::<Stat>().write(value) };
        0
    }

    unsafe extern "C" fn read(
        _: *mut Reent,
        file: *mut c_void,
        out: *mut c_char,
        len: usize,
    ) -> isize {
        let item = unsafe { case_at(file) };
        step(3);
        REQUEST.store(len, Ordering::Release);
        let count = len.min(item.readable);
        assert!(count <= 64);
        // Only the returned region is written. Every written byte is backed.
        let data = unsafe { core::slice::from_raw_parts_mut(out.cast::<u8>(), count) };
        data.fill(b' ');
        let n = count.min(item.prefix.len());
        data[..n].copy_from_slice(&item.prefix[..n]);
        count as isize
    }

    unsafe extern "C" fn close(_: *mut Reent, file: *mut c_void) -> i32 {
        let _ = unsafe { case_at(file) };
        unsafe { (*file.cast::<Handle>()).open = false };
        FILE.store(0, Ordering::Release);
        step(4);
        0
    }

    fn projected(layout: u8) -> bool {
        let (key, symbol) = match layout {
            LAYOUT_UK => (100, 0x5c),
            LAYOUT_US_DVORAK | LAYOUT_US_DVORAK_SWAPCTRLCAPS => (5, 0x78),
            LAYOUT_US_IOPENER | LAYOUT_US_IOPENER_SWAPCTRLCAPS => (58, 0x1b),
            _ => (100, KS_VOID_SYMBOL),
        };
        let (press, release, swap, clean) = probe_stdin::run(|| {
            probe_fifo::reset();
            let press = probe_stdin::check(USBKEYBOARD_PRESSED, key, 0, symbol);
            let release = probe_stdin::check(USBKEYBOARD_RELEASED, key, 0, symbol);
            let swap =
                !matches!(
                    layout,
                    LAYOUT_US_SWAPCTRLCAPS
                        | LAYOUT_US_DVORAK_SWAPCTRLCAPS
                        | LAYOUT_US_IOPENER_SWAPCTRLCAPS
                ) || (probe_stdin::check(USBKEYBOARD_PRESSED, 57, MOD_CONTROL_L, KS_CONTROL_L)
                    && probe_stdin::check(USBKEYBOARD_RELEASED, 57, 0, KS_CONTROL_L));
            [u16::from(press), u16::from(release), u16::from(swap)]
        });
        press == 1 && release == 1 && swap == 1 && clean
    }

    // This is a dedicated serial guest. Refuse an existing default or owner.
    pub(super) unsafe fn run() -> (u32, u32, u32) {
        if ogc_sysbase::find_device(c"/wiikbd.map") >= 0
            || KEYBOARD_LAYOUT_SELECTED.load(Ordering::Acquire)
            || KEYBOARD_INITIALIZED.load(Ordering::Acquire)
        {
            return (0, 0, 0);
        }
        // All fields are scalars, raw pointers, or Option function pointers.
        let mut ops: Devoptab = unsafe { core::mem::zeroed() };
        ops.name = c"englishmapfixture".as_ptr();
        ops.struct_size = core::mem::size_of::<Handle>();
        ops.open_r = Some(open);
        ops.fstat_r = Some(stat);
        ops.read_r = Some(read);
        ops.close_r = Some(close);
        let address = core::ptr::addr_of_mut!(PROVIDER).cast::<Devoptab>();
        unsafe { address.write(ops) };
        let index = unsafe { ogc_sysbase::add_device(address) };
        if index < 0 {
            return (0, 0, 0);
        }
        ogc_sysbase::setDefaultDevice(index);
        let mut selectors = 0;
        let mut observations = 0;
        let mut events = 0;
        for (i, item) in CASES.iter().enumerate() {
            CASE.store(i, Ordering::Release);
            TRACE.store(0, Ordering::Release);
            REQUEST.store(0, Ordering::Release);
            KEYBOARD_LAYOUT_SELECTED.store(false, Ordering::Release);
            let english = || {
                step(5);
                ogc_conf::CONF_LANG_ENGLISH as i32
            };
            select_keyboard_layout(english);
            let selected = KEYBOARD_LAYOUT.load(Ordering::Acquire);
            if selected == item.layout {
                selectors |= 1 << i;
            }
            let expected_request = if item.order == 0x1234 || item.order == 0x12345 {
                item.declared as usize
            } else {
                0
            };
            if TRACE.load(Ordering::Acquire) == item.order
                && REQUEST.load(Ordering::Acquire) == expected_request
                && FILE.load(Ordering::Acquire) == 0
                && KEYBOARD_LAYOUT_SELECTED.load(Ordering::Acquire)
            {
                observations |= 1 << i;
            }
            if projected(item.layout) {
                events |= 1 << i;
            }
            // Different fallback/file cannot replace either resolved owner.
            let stopped = TRACE.load(Ordering::Acquire);
            CASE.store(8, Ordering::Release);
            select_keyboard_layout(|| {
                step(6);
                ogc_conf::CONF_LANG_ENGLISH as i32
            });
            if selected != KEYBOARD_LAYOUT.load(Ordering::Acquire)
                || stopped != TRACE.load(Ordering::Acquire)
            {
                observations &= !(1 << i);
            }
        }
        // Provider and table remain backed until this isolated guest exits.
        (selectors, observations, events)
    }
}

/// Validate one cold in-memory map provider in a dedicated test guest.
///
/// # Safety
/// The caller must own a dedicated, serial guest with no device workers.
#[cfg(all(target_arch = "powerpc", feature = "dolphin-probe-hooks"))]
#[doc(hidden)]
pub unsafe fn dolphin_keyboard_configured_map_provider_probe() -> (u32, u32, u32) {
    unsafe { configured_map_private_probe::run() }
}
