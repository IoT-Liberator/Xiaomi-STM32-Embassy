//! Pure, hardware-independent purifier control.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
pub mod beep;
pub mod boot;
pub mod button;
pub mod curve;
pub mod deadline;
pub mod door;
pub mod fan;
pub mod indicator;
pub mod xmodem;
pub use curve::{CurveParams, CurveSet};
pub mod demand_ramp;
pub mod mean;
pub use mean::Pm25Mean;
pub mod rpm;
pub use rpm::RpmMeter;
pub mod panel;
pub mod profile;

pub mod motor;
pub mod motor_params;
pub mod supervisor;
pub use motor_params::*;
pub use supervisor::*;

pub mod controller;
pub mod settings;
pub use controller::*;
/// Number of calibrated Auto speeds.
pub const AUTO_STEPS: usize = curve::ANCHORS;
/// Number of Favorite levels, including level zero.
pub const FAVORITE_LEVELS: usize = settings::FAVORITE_LEVEL_MAX as usize + 1;
pub use settings::*;

pub mod freshness;
pub use freshness::{Fresh, Pm25Tracker};

pub mod standstill;
pub use standstill::Standstill;

pub mod filter;
pub use filter::{FilterAccount, FilterLife, Wear};
