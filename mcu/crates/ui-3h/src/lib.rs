//! Key gestures of the 3H, together with everything of the shared renderer.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

pub mod input;
pub use purifier_ui::*;
