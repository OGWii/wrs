//! Input adapter for examples that use the process-global controller manager.

use crate::controller_input::{self, Input};
use ogc_controller::ControllerManager;
#[cfg(feature = "wii-controllers")]
use ogc_controller::MAX_CONTROLLERS;

static mut MANAGER: ControllerManager = ControllerManager::new();
#[cfg(feature = "wii-controllers")]
static mut STICK_MAPPER: ogc_controller::DigitalStickMapper<MAX_CONTROLLERS> =
    ogc_controller::DigitalStickMapper::new();

pub fn init(usb_hid: bool, bluetooth: bool) {
    // SAFETY: each example has one main thread and owns this manager for its lifetime.
    unsafe {
        let manager = &mut *core::ptr::addr_of_mut!(MANAGER);
        manager.set_bluetooth_startup_hook(Some(|stage| {
            ogc_system::report(format_args!("Controller startup: {stage}\n"))
        }));
        manager.set_bluetooth_event_hook(Some(|stage| {
            ogc_system::report(format_args!("Controller event: {stage}\n"))
        }));
        if let Err(status) = controller_input::start_manager(
            manager,
            usb_hid,
            bluetooth,
            ControllerManager::enable_joycon_join_chord,
        ) {
            ogc_system::report(format_args!(
                "Controller initialization: Bluetooth initialization failed ({status})\n"
            ));
        }
    }
}

#[cfg(not(feature = "wii-controllers"))]
pub fn poll() -> Input {
    let ticks = ogc_system::time();
    let snapshot = unsafe { (&mut *core::ptr::addr_of_mut!(MANAGER)).scan_at(ticks) };
    controller_input::report_controller_errors(&snapshot);
    let input = controller_input::project_snapshot(snapshot, ticks);
    #[cfg(feature = "action-trace")]
    controller_input::action_trace::check_failed();
    input
}

#[cfg(feature = "wii-controllers")]
pub fn poll_with_profile(
    profile: crate::half_controller_input::HalfControllerProfile,
    menu: &mut ogc_home_overlay::PlayerOrderMenu,
    mut present: impl FnMut(&ogc_home_overlay::PlayerOrderMenu),
) -> Input {
    let (snapshot, ticks) = loop {
        let ticks = ogc_system::time();
        // SAFETY: each example runs a single, non-reentrant input loop.
        let manager = unsafe { &mut *core::ptr::addr_of_mut!(MANAGER) };
        let snapshot = manager.scan_at(ticks);
        controller_input::report_controller_errors(&snapshot);
        let pause = menu.update(&snapshot);
        manager.sync_switch_player_lights(menu.slots());
        if !pause {
            break (snapshot, ticks);
        }
        if menu.is_open() {
            present(menu);
        }
        ogc_video::wait_vsync();
    };
    let input = match crate::half_controller_input::project_wii_half_snapshot(
        snapshot,
        ticks,
        profile,
        unsafe { &mut *core::ptr::addr_of_mut!(STICK_MAPPER) },
    ) {
        Ok(input) => input,
        Err(error) => {
            ogc_system::report(format_args!(
                "Joy-Con half input mapping failed: {error:?}\n"
            ));
            controller_input::project_snapshot(snapshot, ticks)
        }
    };
    #[cfg(feature = "action-trace")]
    controller_input::action_trace::check_failed();
    input
}

/// # Safety
/// The caller owns an initialized video mode and a writable, inactive XFB
/// allocated for that mode. No other aliases may access it during this draw.
#[cfg(feature = "wii-controllers")]
pub unsafe fn draw_order(
    menu: &ogc_home_overlay::PlayerOrderMenu,
    mode: *mut ogc_video::GxrModeObj,
    draw: *mut core::ffi::c_void,
) {
    // SAFETY: use the same uncached alias and video allocation as the game.
    let (width, height, words) = unsafe {
        let count = ogc_video::sys::get_frame_buffer_size(mode) as usize / 4;
        let pixels = ogc_core::mem_k0_to_k1(draw as usize) as *mut u32;
        (
            (*mode).fb_width,
            (*mode).xfb_height,
            core::slice::from_raw_parts_mut(pixels, count),
        )
    };
    let stride = ogc_video::sys::xfb_stride_bytes(width) as usize / 4;
    words.fill(0x1080_1080);
    if let Some(mut canvas) =
        ogc_home_overlay::XfbMenuCanvas::new(words, width.into(), height.into(), stride)
    {
        menu.draw(&mut canvas);
    } else {
        ogc_system::report(format_args!(
            "Controller menu: invalid framebuffer layout\n"
        ));
    }
}
