//! On 3H, panel.rs dispatches gestures and drives the display. It forwards
//! effects to runtime/control.rs even during OLED recovery. The polling
//! loop on the other boards samples keys in keys.rs.
#[cfg(hardware = "mb3")]
pub(crate) mod button;
#[cfg(hardware = "mb3")]
pub(crate) mod buzzer;
#[cfg(hardware = "mb3")]
pub(crate) mod indicators;
#[cfg(not(hardware = "mb3"))]
pub(crate) mod keys;
#[cfg(hardware = "mb3")]
pub(crate) mod panel;
#[cfg(hardware = "mb3")]
pub(crate) mod touch;
