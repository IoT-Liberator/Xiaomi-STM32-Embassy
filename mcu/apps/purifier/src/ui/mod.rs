//! Local controls and presentation. panel.rs consumes timestamped key
//! samples, applies actions and publishes pictures when an OLED is fitted.
//! The motor supervisor runs independently of the keys and display.
pub(crate) mod buzzer;
#[cfg(oled)]
mod display;
mod effects;
pub(crate) mod keys;
pub(crate) mod panel;
