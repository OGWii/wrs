#![no_std]
//! App-owned HOME overlay policy and host bridge for Wii SDK apps.
//!
//! Apps own video, input polling and system actions. This crate uses no GX
//! state, IO callbacks or global system hooks and does not run automatically
//! in an unrelated app.

extern crate alloc;

pub mod controller_dashboard;
pub mod controller_render;
pub mod dev_layout;
pub mod home_overlay;
pub mod home_overlay_app;
pub mod home_overlay_host;
pub mod joycon_menu;
pub mod menu_canvas;
pub mod speaker_action;
pub mod wireless_settings;
pub use home_overlay::{OpenSignal, OperationResult, OverlayControl, OverlayError, Request};
pub use home_overlay_app::{
    AppHomeOverlay, Capabilities, ChromeKind, DrawError, FrameAction, Key, OverlayInput,
    OverlayText, Page, PointerPosition, RectSpec, SCAN_BLUETOOTH_LABEL, Slot,
};
pub use home_overlay_host::{HomeOverlaySession, HostFrameError, OverlayHost, OverlayLoopHost};

mod player_order_menu;
mod xfb_canvas;
pub use player_order_menu::PlayerOrderMenu;
pub use xfb_canvas::XfbMenuCanvas;
