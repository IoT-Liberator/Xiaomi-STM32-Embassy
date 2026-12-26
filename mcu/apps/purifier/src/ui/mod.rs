//! Panel tasks consume key edges. The polling loop samples keys in keys.rs.
#[cfg(hardware = "mb3")]
pub(crate) mod button;
#[cfg(hardware = "mb3")]
pub(crate) mod buzzer;
#[cfg(hardware = "mb3")]
pub(crate) mod display;
#[cfg(hardware = "mb3")]
pub(crate) mod indicators;
#[cfg(not(hardware = "mb3"))]
pub(crate) mod keys;
#[cfg(hardware = "mb3")]
pub(crate) mod touch;
