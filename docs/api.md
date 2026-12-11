# API Guide

This workspace is organized around Rust-facing APIs. The examples below prefer
typed wrappers and `Result`-returning helpers; raw pointer calls remain available
only in low-level modules where the hardware boundary requires them.

The snippets below are runtime snippets for the Wii PowerPC target. Check
or build crates with `--target ./targets/powerpc-nintendo-none.json`; they are not
examples of supported host execution.

## Video and console

```rust
use ogc_video as video;

video::init();
let con = video::console_get_default();
video::console_select(con);
let _ = video::console_write(b"hello from Rust\n");
video::wait_vsync();
```

## USB and storage

For files, use the [read-only SD and USB examples](exfat.md#read-only-examples).
`ogc_blockfs::usb::UsbMount` owns one USB storage slot. It selects the
filesystem and handles transport setup; don't open a second raw handle or
shut down the global USB service to release that slot.

For non-storage devices, enumerate the required interface before opening a
device. This example borrows an already initialized USB service and the
caller's output buffer. For `Ok(n)`, use only `&entries[..n]`.

```rust
use ogc_usb as usb;

pub fn hid_devices(entries: &mut [usb::UsbDeviceEntry]) -> usb::Result<usize> {
    usb::device_list(entries, usb::USB_CLASS_HID)
}
```

The service owner checks `usb::try_initialize()` at startup. If you open
a selected entry, pass its `device_id`, `vid` and `pid` to
`usb::open_device_handle`. Check `usb::close_device_handle(&mut fd)` even if
the device operation fails. Only the service owner should call and check
`usb::try_deinitialize()`, after all clients have finished.

## Networking

```rust
use lwip_sys as lwip;

let fd = lwip::socket(lwip::AF_INET, lwip::SOCK_STREAM, lwip::IPPROTO_TCP);
if fd >= 0 {
    let _ = lwip::close(fd);
}
```

## Keyboard input

```rust
use wiikeyboard_sys as keyboard;

let _ = keyboard::initialize();
let _ = keyboard::init(None);
let _ = keyboard::scan();
let _ = keyboard::flush_events();
```

## Wii Remote and WPAD

```rust
use wpad_sys as wpad;

wpad::init();
wpad::scan_pads();
let _ = wpad::read_pending(0, core::ptr::null_mut());
```

## Audio

```rust
use asnd_sys as asnd;

asnd::init();
let _ = asnd::get_time();
let _ = asnd::get_first_unused_voice();
```

```rust
use aesnd;

aesnd::init();
let _voice = aesnd::allocate_voice(None);
```

## MOD playback

```rust
use modplay_capi as modplay;

let mut player = core::mem::MaybeUninit::<modplay::ModPlay>::zeroed();
unsafe {
    modplay::mod_play_init(player.as_mut_ptr());
    let _ = modplay::mod_play_set_frequency(player.as_mut_ptr(), 48_000);
}
```

## SMB

```rust
use tinysmb_sys as smb;

let mut conn: smb::SmbConn = 0;
unsafe {
    let _ = smb::init(core::ptr::null(), core::ptr::null(), core::ptr::null(), core::ptr::null());
    let _ = smb::connect(&mut conn, core::ptr::null(), core::ptr::null(), core::ptr::null(), core::ptr::null());
}
```

## Notes

- Prefer the wrapper crates for Rust code; they expose typed errors and `Result`
  helpers where fallible hardware calls are modeled.
- The `*_sys` crates are low-level implementation boundaries, not exported low-level Rust API
  low-level adapters.
- If a function takes a raw pointer, treat it as `unsafe` unless the docs for
  that crate state a safe invariant.
