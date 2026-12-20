//! Native Chromium OOBE screen bindings. No access to kernel services.
#![no_std]
extern crate alloc;
pub use slint;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Show(Step),
    Open(&'static str),
    Close(&'static str),
    Focus(&'static str),
    Act(&'static str),
}
include!(concat!(env!("OUT_DIR"), "/screens.rs"));
slint::include_modules!();
