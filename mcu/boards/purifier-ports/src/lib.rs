//! Board bindings for the four emulator targets. Build one product per ELF.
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
#[cfg(feature = "stock-loader")]
pub use board::loader;
#[cfg(feature = "vb4")]
pub use board::start;
#[cfg(any(feature = "mb5", feature = "vb4"))]
pub use board::take_reset_cause;
#[cfg(feature = "hal")]
pub use board::{Bus, Oled, Ports, emergency_stop, init};

#[cfg(any(test, feature = "hal"))]
mod inputs;
