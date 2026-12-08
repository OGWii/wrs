#![no_std]
#![forbid(unsafe_code)]

//! Controller wire formats and normalized reports, independent of the CPU,
//! allocator, and transport. Callers own the bus, timers and pairing storage.

#[cfg(test)]
extern crate alloc;

mod model;
pub use model::*;
pub mod gamecube_usb;
pub mod hid;
pub mod hidp;
pub mod reports;
pub mod switch;
pub mod usb_switch;
pub mod xbox_report;
