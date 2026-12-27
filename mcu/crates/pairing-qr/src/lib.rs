//! QR code of the Matter onboarding payload.
//!
//! The pairing page has room for a version 1 code at 3 px per module next to the code column.
//! A payload that does not fit version 1 at level L moves to version 2 at level M and 2 px per
//! module; anything longer is refused, never cut.

#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use qrcodegen_no_heap::{QrCode, QrCodeEcc, Version};

/// Largest version drawn.
const MAX_VERSION: Version = Version::new(2);
/// Buffer for the largest version.
const BUF: usize = MAX_VERSION.buffer_len();
/// Side of the largest version, in modules.
pub const MAX_SIDE: usize = 25;

/// The payload does not fit the largest QR version drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

/// An encoded QR code, modules row by row (bit `x` of `rows[y]`, set = dark).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Qr {
    side: u8,
    scale: u8,
    rows: [u32; MAX_SIDE],
}

impl Qr {
    /// Encode `payload`: version 1 at level L, else version 2 at level M.
    ///
    /// # Errors
    /// [`TooLarge`] when neither fits.
    pub fn encode(payload: &str) -> Result<Self, TooLarge> {
        let mut temp = [0u8; BUF];
        let mut out = [0u8; BUF];
        let attempts = [
            (Version::new(1), QrCodeEcc::Low, 3),
            (Version::new(2), QrCodeEcc::Medium, 2),
        ];
        for (version, ecl, scale) in attempts {
            if let Ok(code) = QrCode::encode_text(
                payload, &mut temp, &mut out, ecl, version, version, None, false,
            ) {
                return Ok(Self::copy(&code, scale));
            }
        }
        Err(TooLarge)
    }

    /// An empty code, used to overwrite a shown one.
    #[must_use]
    pub const fn blank() -> Self {
        Self {
            side: 0,
            scale: 0,
            rows: [0; MAX_SIDE],
        }
    }

    fn copy(code: &QrCode<'_>, scale: u8) -> Self {
        let side = u8::try_from(code.size()).unwrap_or(0);
        let mut rows = [0u32; MAX_SIDE];
        for (y, row) in rows.iter_mut().enumerate().take(usize::from(side)) {
            for x in 0..side {
                let (xi, yi) = (i32::from(x), i32::try_from(y).unwrap_or(0));
                if code.get_module(xi, yi) {
                    *row |= 1 << x;
                }
            }
        }
        Self { side, scale, rows }
    }

    /// Side in modules (21 or 25).
    #[must_use]
    pub const fn side(&self) -> u8 {
        self.side
    }

    /// Pixels per module (3 or 2).
    #[must_use]
    pub const fn scale(&self) -> u8 {
        self.scale
    }

    /// Whether module `(x, y)` is dark; outside the code it is light.
    #[must_use]
    pub fn dark(&self, x: u8, y: u8) -> bool {
        x < self.side
            && self
                .rows
                .get(usize::from(y))
                .is_some_and(|row| row & (1 << x) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_longer_text_gets_a_larger_code_and_a_too_long_one_is_refused() {
        let v1 = Qr::encode("TEST").unwrap_or_else(|_| Qr::blank());
        assert_eq!((v1.side(), v1.scale()), (21, 3));
        let v2 = Qr::encode("ABCDEFGHIJKLMNOPQRSTUVWXYZ").unwrap_or_else(|_| Qr::blank());
        assert_eq!((v2.side(), v2.scale()), (25, 2));
        assert_eq!(
            Qr::encode("abcdefghijklmnopqrstuvwxyz0123456789"),
            Err(TooLarge)
        );
        assert!(!v2.dark(v2.side(), 0));
        assert!(!Qr::blank().dark(0, 0));
    }
}
