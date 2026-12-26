//! On 3H, panel.rs dispatches gestures and drives the display. It forwards
//! effects to runtime/control.rs even during OLED recovery. On the other boards
//! keys.rs owns the key sampler and feeds timestamped input to control.
#[cfg(hardware = "mb3")]
pub(crate) mod button;
#[cfg(hardware = "mb3")]
pub(crate) mod buzzer;
#[cfg(not(hardware = "mb3"))]
pub(crate) mod display;
#[cfg(hardware = "mb3")]
pub(crate) mod effects;
#[cfg(hardware = "mb3")]
pub(crate) mod indicators;
#[cfg(not(hardware = "mb3"))]
pub(crate) mod keys;
#[cfg(hardware = "mb3")]
pub(crate) mod panel;
#[cfg(hardware = "mb3")]
pub(crate) mod touch;
