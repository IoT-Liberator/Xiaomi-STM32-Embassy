//! The settings EEPROM of the Air Purifier 3H, as its original firmware 0017 (v17) lays it out:
//! how to recognise it and where the words are that this firmware uses. The whole layout and
//! the evidence for it are in `docs/EEPROM_LAYOUT.md`.
//!
//! The crate is pure data: no I/O, no allocation.
#![no_std]

use core::ops::Range;

mod settings;

pub use settings::{Cell, filter_uid, uid_words};

/// Device capacity in bytes.
pub const SIZE: usize = 8192;
/// 7-bit I2C address of the device.
pub const I2C_ADDRESS: u8 = 0x50;
/// The two 16-byte `Cola` strings. They may identify the device: never log them.
pub const COLA: [Range<usize>; 2] = [0x02A0..0x02B0, 0x02C0..0x02D0];

/// Start of the model marker.
const MARKER_ADDRESS: usize = 0x0020;
/// The model text with its terminating NUL. v17 initialises the EEPROM again when the text
/// is not there.
const MARKER: [u8; 16] = *b"smartmi_air_ma4\0";

/// Whether this is a whole image with the model marker.
#[must_use]
pub fn recognises(bytes: &[u8]) -> bool {
    bytes.len() == SIZE
        && bytes
            .get(MARKER_ADDRESS..)
            .is_some_and(|rest| rest.starts_with(&MARKER))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_needs_its_length_the_text_and_the_terminator() {
        let mut image = [0xFF; SIZE];
        assert!(!recognises(&image));
        image[0x20..0x30].copy_from_slice(b"smartmi_air_ma4\0");
        assert!(recognises(&image));
        assert!(!recognises(&image[..SIZE - 1]));
        assert!(!recognises(&[]));
        image[0x2F] = b'x';
        assert!(!recognises(&image));
        image[0x2F] = 0;
        image[0x2E] = b'5';
        assert!(!recognises(&image));
    }
}
