//! Host-testable control intent and MIoT properties for the CA4 humidifier.
//!
//! The application transitions between requested modes and reports supplied
//! observations. There is no binary target or interface that drives an actuator.

#![no_std]
#![forbid(unsafe_code)]

#[path = "../../../products/humidifier/mod.rs"]
pub mod products;

mod control;
mod power_time;
mod properties;
mod settings;
mod state;

pub use control::Decision;
pub use state::{Demand, FanLevel, Humidifier, Observations};

#[cfg(test)]
mod product_tests;
