//! Purifier screens and presentation state for 128 by 96 pixel grayscale panels.
//!
//! - [`gfx`]: glyphs, bitmaps and rectangles on a [`display_core::Framebuffer`].
//! - [`ring`]: the rings of held gestures, confirmations and the boot logo.
//! - [`qr`]: the pairing QR code.
//! - [`screens`]: every screen, drawn whole.
//! - [`ui`]: the layer stack, panel brightness, wake, dimming and burn-in shift.
//!
//! Fonts (Inter, SIL OFL 1.1), icons and pictures are prerendered by `../ui-3h/assets/gen.py` into
//! [`assets`] and [`art`]; only rings are antialiased at run time.
#![no_std]
#![deny(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[rustfmt::skip]
// Sections for the pictures, no code.
#[allow(unsafe_code)]
pub mod art;
#[rustfmt::skip]
pub mod assets;
mod effect;
pub mod fmt;
pub mod gfx;
pub use effect::{Edge, Effect};
mod profile;
pub use pairing_qr as qr;
pub use profile::Profile;
pub mod ring;
pub mod screens;
pub mod ui;

pub use ui::{
    ConfirmAction, Frame, Function, HoldAction, NetUi, Note, Overlay, QrRefused, Status, Ui,
};
