//! Board bindings for the Elite, 4, 4 Pro and Smartmi. Build one per ELF.
//! The default host graph contains only timing and input calculations.
#![no_std]

#[cfg(any(
    all(
        feature = "meb1",
        any(feature = "mb5", feature = "vb4", feature = "za1")
    ),
    all(feature = "mb5", any(feature = "vb4", feature = "za1")),
    all(feature = "vb4", feature = "za1"),
))]
compile_error!("select one board per ELF");

pub mod timing;

#[cfg(feature = "hal")]
mod board;
#[cfg(all(feature = "hal", not(feature = "meb1")))]
pub use board::loader;
#[cfg(feature = "meb1")]
pub use board::receive;
#[cfg(feature = "hal")]
pub use board::start;
#[cfg(feature = "hal")]
pub use board::{Bus, Oled, Ports, emergency_stop, init, program, take_reset_cause, unique_id};

#[cfg(any(test, feature = "hal"))]
mod inputs;
