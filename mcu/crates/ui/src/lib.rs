//! Purifier screens and presentation state for 128 by 96 pixel grayscale panels.
//!
//! - [`gfx`]: glyphs, bitmaps and rectangles on a [`display_core::Framebuffer`].
//! - [`ring`]: the progress ring of held gestures.
//! - [`qr`]: the pairing QR code.
//! - [`screens`]: every screen, drawn whole.
//! - [`ui`]: the layer stack, panel brightness, wake, dimming and burn-in shift.
//!
//! Fonts (Inter, SIL OFL 1.1) and antialiased shapes are prerendered by `../ui-3h/assets/gen.py` into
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
mod effect;
pub mod fmt;
pub mod gfx;
pub use effect::{Edge, Effect};
mod profile;
pub use pairing_qr as qr;
pub use profile::{Hints, Profile};
pub mod ring;
pub mod screens;
pub mod ui;

pub use ui::{ConfirmAction, Frame, HoldAction, NetUi, Note, Overlay, QrRefused, Status, Ui};
