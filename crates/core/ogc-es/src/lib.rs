#![no_std]

#[cfg(not(target_arch = "powerpc"))]
compile_error!(
    "This crate targets Wii/GameCube PowerPC only. Use the powerpc-nintendo-none target."
);

pub extern crate ogc_es_sys as sys;
pub use sys::*;

pub mod import;
pub mod remove;
