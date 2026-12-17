#![no_std]
//! Shared Wii Mii SDK (`ogc-mii`).
//!
//! Portable Rust port of HBC Reborn's public-domain C Mii SDK
//! (`sdk/mii/mii.h`, `mii.c`, `miidraw.h`, `miidraw.c`, `miibody.c`, `miifx.c`).
//!
//! Portable data, database, Wii Remote buffer, resource, mesh, face-mask,
//! body-animation, and particle-effect modules compile and test on both host
//! targets and Wii PowerPC. Hardware NAND, Wi-Fi MAC, Wii Remote EEPROM, and
//! GX rendering backends are gated behind `cfg(target_arch = "powerpc")`.

extern crate alloc;

#[cfg(test)]
extern crate std;

pub mod database;
pub mod error;
pub mod record;
pub mod remote;
#[cfg(target_arch = "powerpc")]
pub mod wii_io;
#[cfg(any(target_arch = "powerpc", test))]
mod wii_state;

pub mod body;
#[cfg(target_arch = "powerpc")]
pub mod draw;
pub mod face;
pub mod fx;
pub mod geometry;
pub mod model;
pub mod resource;

pub use database::*;
pub use error::*;
pub use record::*;
pub use remote::*;
#[cfg(target_arch = "powerpc")]
pub use wii_io::*;

pub use body::*;
#[cfg(target_arch = "powerpc")]
pub use draw::*;
pub use face::*;
pub use fx::*;
pub use geometry::*;
pub use model::*;
pub use resource::*;
