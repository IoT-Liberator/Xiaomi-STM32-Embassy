//! Input and display services. Each board owns the concrete bus, keys and timers.
#![no_std]
#![forbid(unsafe_code)]

mod screen;
pub use screen::Screen;

mod input;
pub use input::{KeyInput, SerialGestures};

#[cfg(feature = "embassy")]
mod outputs;
#[cfg(feature = "embassy")]
pub use outputs::{BeepRequest, BuzzerRequests, IndicatorRequests};
mod mailbox;
pub use mailbox::Mailbox;

mod controls;
mod product;
pub use controls::{Controls, Effect, HeldKey, Hold, Host};
pub use product::{ProductPanel, status};
pub use purifier_ui::{Status, art, screens::TempUnit};
