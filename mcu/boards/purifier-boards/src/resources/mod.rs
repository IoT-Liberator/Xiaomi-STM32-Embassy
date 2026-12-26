//! Peripheral ownership after common initialization in init.rs.
//! Board distributes handles to individual tasks. Ports retains the buses
//! in the control loop and hands off the display and the motor once.
#[cfg(feature = "mb3")]
mod tasks;
#[cfg(feature = "mb3")]
pub use tasks::{Board, IdleLines, OledBus};

#[cfg(feature = "ports")]
mod control;
#[cfg(feature = "ports")]
pub use control::{Bus, Motor, Ports};

/// The board handle retained by control-loop applications.
#[cfg(feature = "ports")]
pub type Board = Ports;
