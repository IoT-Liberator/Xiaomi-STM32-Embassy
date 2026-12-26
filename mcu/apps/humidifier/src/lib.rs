//! Host-testable control intent and MIoT properties for the CA4 humidifier.
//!
//! The application transitions between requested modes and reports supplied
//! observations. There is no binary target or interface that drives an actuator.

#![no_std]
#![forbid(unsafe_code)]

mod properties;
mod state;

pub use state::{Demand, FanLevel, Humidifier, Observations};
