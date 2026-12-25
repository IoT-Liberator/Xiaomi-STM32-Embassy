//! Board bindings for the Elite, 4, 4 Pro and Smartmi. The Elite has a program of its own,
//! the other three share one.
//! The default host graph contains only timing and input calculations.
#![no_std]

#[cfg(all(feature = "meb1", feature = "gd32"))]
compile_error!("select one program per ELF");

pub mod timing;

#[cfg(feature = "hal")]
mod board;
#[cfg(feature = "meb1")]
pub use board::receive;
#[cfg(feature = "hal")]
pub use board::start;
#[cfg(feature = "hal")]
pub use board::{Bus, Oled, Ports, emergency_stop, init, program, take_reset_cause, unique_id};
#[cfg(all(feature = "hal", not(feature = "meb1")))]
pub use board::{
    identify::{Kind, kind},
    loader,
};

#[cfg(any(test, feature = "hal"))]
mod inputs;
