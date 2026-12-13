//! Typed, byte-preserving model of the settings EEPROM (FT24C64A, 8 KiB, I2C1) of the Air Purifier 3H,
//! as laid out by stock firmware v17. Layout and evidence: `docs/rust-rewrite/EEPROM_LAYOUT.md`.
//!
//! The crate is pure data: no I/O, no allocation. [`Image`] owns the raw bytes and is the single
//! source of truth; every typed item is a view onto it, so bytes we do not understand survive any
//! sequence of typed reads and writes unchanged. Decoding never validates, clamps or normalises:
//! each [`Value`] round-trips every byte pattern, and range checks are separate, explicit calls.
#![no_std]

mod diff;
pub mod fields;
mod record;
mod settings;
mod slot;
mod value;

pub use diff::PageWrite;
pub use fields::{Confidence, Field, FieldInfo, Region, UNKNOWN_REGIONS};
pub use record::Record;
pub use settings::{Cell, filter_uid, uid_words};
pub use slot::{Location, SLOT_COUNT, Slot, location};
pub use value::*;

/// Device capacity in bytes.
pub const SIZE: usize = 8192;
/// Write-page size in bytes. v17 addresses the device as `page * 32 + offset`.
pub const PAGE_SIZE: usize = 32;
/// 7-bit I2C address of the device.
pub const I2C_ADDRESS: u8 = 0x50;
/// Model marker v17 expects at [`fields::MARKER`], followed by a NUL. If it is absent v17
/// re-initialises the EEPROM at boot.
pub const MODEL_MARKER: [u8; 15] = *b"smartmi_air_ma4";
/// Recognise a verified v17 buffer without copying the entire image onto the stack.
#[must_use]
pub fn recognises(bytes: &[u8]) -> bool {
    bytes.len() == SIZE
        && bytes
            .get(fields::MARKER.range())
            .is_some_and(|field| Marker::decode(field).is_v17_model())
}

/// Value v17 keeps in [`fields::STORED_VERSION`]; at boot it rewrites the field when it differs.
pub const V17_STORED_VERSION: u32 = 17;

/// Why raw bytes could not become an [`Image`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error {
    /// The input is not exactly [`SIZE`] bytes long.
    WrongLength {
        /// Length that was supplied.
        got: usize,
    },
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::WrongLength { got } => write!(f, "EEPROM image must be {SIZE} bytes, got {got}"),
        }
    }
}

impl core::error::Error for Error {}

/// A complete EEPROM image.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    bytes: [u8; SIZE],
}

impl core::fmt::Debug for Image {
    /// Never prints content: an image holds device-specific data.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Image").finish_non_exhaustive()
    }
}

impl Image {
    /// An erased device: every byte `0xFF`.
    #[must_use]
    pub const fn blank() -> Self {
        Self {
            bytes: [0xFF; SIZE],
        }
    }

    /// Wraps a full-size array.
    #[must_use]
    pub const fn from_array(bytes: [u8; SIZE]) -> Self {
        Self { bytes }
    }

    /// Copies an image out of a slice.
    ///
    /// # Errors
    /// [`Error::WrongLength`] unless the slice is exactly [`SIZE`] bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        <[u8; SIZE]>::try_from(bytes)
            .map(Self::from_array)
            .map_err(|_| Error::WrongLength { got: bytes.len() })
    }

    /// The raw bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; SIZE] {
        &self.bytes
    }

    /// Consumes the image and returns the raw bytes.
    #[must_use]
    pub fn into_bytes(self) -> [u8; SIZE] {
        self.bytes
    }

    /// Decodes one field. Infallible and lossless; see [`Value`].
    #[must_use]
    pub fn get<V: Value>(&self, field: Field<V>) -> V {
        V::decode(&self.bytes[field.range()])
    }

    /// Encodes one field. Changes exactly the bytes of that field.
    pub fn set<V: Value>(&mut self, field: Field<V>, value: &V) {
        value.encode(&mut self.bytes[field.range()]);
    }

    /// Whether the v17 model marker (text plus terminating NUL) is present.
    #[must_use]
    pub fn has_model_marker(&self) -> bool {
        self.get(fields::MARKER).is_v17_model()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_bytes_checks_the_length() {
        assert_eq!(
            Image::from_bytes(&[0; SIZE - 1]),
            Err(Error::WrongLength { got: SIZE - 1 })
        );
        assert_eq!(
            Image::from_bytes(&[0; SIZE + 1]),
            Err(Error::WrongLength { got: SIZE + 1 })
        );
        assert_eq!(Image::from_bytes(&[]), Err(Error::WrongLength { got: 0 }));
        assert_eq!(Image::from_bytes(&[0xFF; SIZE]), Ok(Image::blank()));
    }

    #[test]
    fn blank_is_erased_and_has_no_marker() {
        let image = Image::blank();
        assert!(image.as_bytes().iter().all(|&b| b == 0xFF));
        assert!(!image.has_model_marker());
    }

    #[test]
    fn marker_needs_text_and_terminator() {
        let mut image = Image::blank();
        image.set(fields::MARKER, &Marker::v17_model());
        assert!(image.has_model_marker());
        assert!(recognises(image.as_bytes()));
        assert!(!recognises(&image.as_bytes()[..SIZE - 1]));
        assert_eq!(&image.as_bytes()[0x20..0x2F], &MODEL_MARKER);
        assert_eq!(image.as_bytes()[0x2F], 0);
        let mut bytes = image.into_bytes();
        bytes[0x2F] = b'x';
        assert!(!Image::from_array(bytes).has_model_marker());
        assert!(!recognises(&bytes));
        bytes[0x2F] = 0;
        bytes[0x2E] = b'5';
        assert!(!recognises(&bytes));
    }
}
