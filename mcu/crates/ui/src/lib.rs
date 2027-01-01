//! Purifier screens and presentation state for 128 by 96 pixel grayscale panels.
//!
//! - [`gfx`]: glyphs, bitmaps and rectangles on a [`display_core::Framebuffer`].
//! - [`ring`]: the rings of held gestures, confirmations and the boot logo.
//! - [`qr`]: the pairing QR code.
//! - [`screens`]: every screen, drawn whole.
//! - [`ui`]: the layer stack, panel brightness, wake, dimming and burn-in shift.
//!
//! Fonts (Inter, SIL OFL 1.1), icons and pictures are prerendered by `assets/src/main.rs` into
//! [`assets`] and [`art`]; only rings are antialiased at run time.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

// Headless builds still use the artwork type in the shared UI API.
#[cfg_attr(not(any(
    artwork = "ThreeH", artwork = "Elite", artwork = "Four",
    artwork = "FourPro", artwork = "Smartmi"
)), allow(unused_imports))]
#[rustfmt::skip]
pub mod art;
#[rustfmt::skip]
pub mod assets;
mod feedback;
pub mod fmt;
pub mod gfx;
pub mod keys;
pub mod panel;
pub use panel::Edge;
pub use purifier_core::panel::Effect;
mod profile;
pub use pairing_qr as qr;
pub use profile::{PanelProfile, Profile};
pub mod ring;
pub mod screens;
mod status;
pub mod ui;
pub use status::SecondaryReading;

pub use ui::{
    ConfirmAction, Frame, Function, HoldAction, NetUi, Note, Overlay, QrRefused, Status, Ui,
};
