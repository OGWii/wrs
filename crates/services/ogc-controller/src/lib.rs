#![no_std]
//! Production controller model, decoding, and Wii/GameCube polling.
//! Portable protocol code is tested directly on the host. Hardware polling
//! is available only on PowerPC and always uses the real PAD/WPAD/IOS paths.

mod handoff;
pub use handoff::JoyConHandoff;
mod transitions;
pub use transitions::*;
mod digital_stick;
pub mod keyboard;
pub use digital_stick::*;
mod model;
pub use model::*;
#[cfg(any(test, target_arch = "powerpc"))]
mod joycon;
#[cfg(any(test, target_arch = "powerpc"))]
mod recovery;
#[cfg(any(test, target_arch = "powerpc"))]
mod player_seats;
mod roster;
pub use roster::*;
pub mod hid;
mod reports;
pub use reports::*;
#[cfg(any(test, target_arch = "powerpc"))]
mod usb_report_state;
#[cfg(target_arch = "powerpc")]
use ogc_controller_protocol::xbox_report;
pub use ogc_bt_sync::switch::*;
pub mod usb_hid;
#[cfg(target_arch = "powerpc")]
use ogc_controller_protocol::usb_switch;

#[cfg(target_arch = "powerpc")]
mod hardware;
#[cfg(target_arch = "powerpc")]
pub use hardware::*;


// The controlled Joy-Con wake test must not discover or page the device.
#[cfg(any(test, target_arch = "powerpc"))]
const fn automatic_bluetooth_discovery() -> bool {
    !cfg!(feature = "bluetooth-explicit-discovery-probe")
}

#[cfg(test)]
mod discovery_policy_tests {
    #[test]
    fn automatic_search_is_disabled_only_in_the_explicit_discovery_probe() {
        assert_eq!(
            super::automatic_bluetooth_discovery(),
            !cfg!(feature = "bluetooth-explicit-discovery-probe")
        );
    }
}
