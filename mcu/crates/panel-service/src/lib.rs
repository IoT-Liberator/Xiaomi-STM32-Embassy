//! Input and display services. Each board owns the concrete bus, keys and timers.
#![no_std]
#![forbid(unsafe_code)]

mod screen;
pub use screen::Screen;

mod input;
pub use input::{KeyInput, SerialGestures};
