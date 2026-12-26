//! Peripheral ownership after common initialization in init.rs.
//! Board distributes handles to individual tasks. Ports retains the buses
//! in the control loop and hands off the display and the motor once.
mod motor;
pub use motor::Motor;

#[cfg(feature = "mb3")]
mod tasks;
#[cfg(feature = "mb3")]
pub use tasks::{Board, IdleLines, OledBus};

#[cfg(feature = "ports")]
mod control;
#[cfg(feature = "ports")]
pub use control::{Bus, Ports};

/// The board handle retained by control-loop applications.
#[cfg(feature = "ports")]
pub type Board = Ports;

impl Board {
    /// Transfer the motor, its interlocks and its deadline to the executor once.
    pub fn take_motor(&mut self) -> Motor {
        self.motor.take().expect("motor already claimed")
    }
}
