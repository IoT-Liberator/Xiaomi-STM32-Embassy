//! OLED user interface and front-panel input of the 3H, run by the STM32 from its own state.
//!
//! - [`gfx`]: glyphs, bitmaps and rectangles on a [`drv_ssd1327::Framebuffer`].
//! - [`ring`]: the progress ring of held gestures.
//! - [`qr`]: the pairing QR code.
//! - [`screens`]: every screen, drawn whole.
//! - [`ui`]: the layer stack, panel brightness, wake, dimming and burn-in shift.
//! - [`input`]: the front-panel gestures and their feedback.
//!
//! Fonts (Inter, SIL OFL 1.1) and antialiased shapes are prerendered by `assets/gen.py` into
//! [`assets`]; nothing is antialiased at run time.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[rustfmt::skip]
pub mod assets;
pub mod fmt;
pub mod gfx;
pub mod input;
pub use pairing_qr as qr;
pub mod ring;
pub mod screens;
pub mod ui;

pub use ui::{ConfirmAction, Frame, HoldAction, NetUi, Note, Overlay, QrRefused, Status, Ui};
