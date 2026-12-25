//! Board bindings for the Elite, 4, 4 Pro and Smartmi. Elite and the 4 with an
//! STM32 share one program, the three with a GD32 another.
//! The default host graph contains only timing and input calculations.
#![no_std]

#[cfg(all(feature = "f412", feature = "gd32"))]
compile_error!("select one program per ELF");

pub mod timing;

#[cfg(feature = "hal")]
mod board;
#[cfg(feature = "f412")]
pub use board::{loader::signed_version, receive};
#[cfg(feature = "hal")]
pub use board::start;
#[cfg(feature = "hal")]
pub use board::{Bus, Oled, Ports, emergency_stop, init, program, take_reset_cause, unique_id};
#[cfg(feature = "hal")]
pub use board::{Kind, kind, loader};

#[cfg(any(test, feature = "hal"))]
mod inputs;
