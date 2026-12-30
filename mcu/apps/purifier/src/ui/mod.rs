//! OLED panel. Start with panel.rs for the path from timestamped key
//! samples to settings, effects and a display snapshot. Only display.rs
//! waits for SPI. The motor supervisor runs independently of both.
pub(crate) mod buzzer;
mod display;
mod effects;
pub(crate) mod keys;
pub(crate) mod panel;
