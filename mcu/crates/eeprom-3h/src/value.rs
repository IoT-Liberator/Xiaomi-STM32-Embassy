//! Lossless typed values. Every type here round-trips all byte patterns of its width.

use crate::MODEL_MARKER;

mod sealed {
    pub trait Sealed {}
}

/// A fixed-width EEPROM value. `encode(decode(b)) == b` holds for every byte pattern `b`.
///
/// Sealed: the set of value types is part of the layout definition.
pub trait Value: sealed::Sealed + Sized {
    /// Encoded width in bytes.
    const LEN: usize;
    /// Decodes from [`Self::LEN`] bytes. Never panics: missing bytes read as zero, surplus bytes are ignored.
    fn decode(bytes: &[u8]) -> Self;
    /// Encodes into [`Self::LEN`] bytes. Never panics: a shorter buffer receives a prefix.
    fn encode(&self, out: &mut [u8]);
}

/// A value outside the range the v17 setter for that field accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct OutOfRange {
    /// The rejected value.
    pub value: u32,
}

/// Copies as many bytes as both sides hold; the callers in this crate always pass equal lengths.
fn copy(to: &mut [u8], from: &[u8]) {
    for (to, from) in to.iter_mut().zip(from) {
        *to = *from;
    }
}

fn word(bytes: &[u8]) -> u32 {
    let mut raw = [0; 4];
    copy(&mut raw, bytes);
    u32::from_le_bytes(raw)
}

macro_rules! words {
    ($($(#[$doc:meta])* $name:ident $(in $lo:literal..=$hi:literal)?;)+) => {$(
        $(#[$doc])*
        ///
        /// Stored as a little-endian `u32`; any stored value decodes, valid or not.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[cfg_attr(feature = "defmt", derive(defmt::Format))]
        pub struct $name(u32);

        impl $name {
            /// Wraps a raw stored value without validation.
            #[must_use]
            pub const fn from_raw(raw: u32) -> Self {
                Self(raw)
            }

            /// The stored value, unmodified.
            #[must_use]
            pub const fn raw(self) -> u32 {
                self.0
            }

            $(
                /// Smallest value the v17 setter accepts.
                pub const MIN: u32 = $lo;
                /// Largest value the v17 setter accepts.
                pub const MAX: u32 = $hi;

                /// Builds a value v17 would accept.
                ///
                /// # Errors
                /// [`OutOfRange`] if `value` is outside `MIN..=MAX`.
                pub const fn try_new(value: u32) -> Result<Self, OutOfRange> {
                    if value >= Self::MIN && value <= Self::MAX { Ok(Self(value)) } else { Err(OutOfRange { value }) }
                }

                /// Whether the stored value is inside the range the v17 setter accepts.
                #[must_use]
                pub const fn is_valid(self) -> bool {
                    self.0 >= Self::MIN && self.0 <= Self::MAX
                }
            )?
        }

        impl sealed::Sealed for $name {}

        impl Value for $name {
            const LEN: usize = 4;

            fn decode(bytes: &[u8]) -> Self {
                Self(word(bytes))
            }

            fn encode(&self, out: &mut [u8]) {
                copy(out, &self.0.to_le_bytes());
            }
        }
    )+};
}

words! {
    /// Saved operating mode (v17 setter `0x08018334`). The meaning of the individual values is not established.
    Mode;
    /// Use-time counter (setter `0x08018FE4`). v17 adds 300 per 300 active cycles of its periodic task;
    /// seconds are likely but the unit is not proven.
    UseTime;
    /// "App extra" word (setter `0x08018F64`), exposed to the app; purpose unknown.
    AppExtra;
    /// Display/LED brightness level (setter `0x08018998`).
    LedLevel in 0..=2;
    /// Count of I2C bus recoveries (v17 increments it after more than four consecutive bus errors).
    I2cRecoveries;
    /// Saved run state (getter `0x080184EA`); while it is 1 v17 accumulates use time, volume and AQI samples.
    RunState;
    /// Firmware version that last initialised the EEPROM; v17 compares it with 17 at boot.
    StoredVersion;
    /// Child lock (setter `0x08019070`).
    ChildLock in 0..=1;
    /// Country code (setter `0x08019128`); the code-to-country mapping is unknown.
    Country;
    /// AQI threshold "good, high bound" (setter `0x080180CC`). v17 validates it against other thresholds; not modelled.
    AqiThreshold;
    /// Saved LED on/off state (setter `0x08018A40`); distinct from [`LedLevel`].
    LedState;
    /// Fan speed set-point for a level or the favourite mode (setters `0x08018514`, `0x08018890`).
    /// The unit is not proven; do not treat it as RPM.
    Speed;
    /// Weighted filter-use aggregate (setter `0x08018C50`): not plain run time.
    FilterUse;
    /// Purified-volume counter (setter `0x08018D44`); unit unknown.
    PurifyVolume;
    /// Running sum for the average-AQI figure (`0x08018DA8`).
    AqiSum;
    /// Sample count for the average-AQI figure (`0x08018DA8`).
    AqiSamples;
    /// Configured filter life in weighted hours (setter `0x08018B9C`).
    FilterMaxTime in 2000..=6000;
    /// Beeper on/off state (setter `0x08018AE8`).
    BeepState;
    /// A slot-mapped word whose meaning is unknown or only partly known.
    RawWord;
}

/// The 16-byte marker slot at the start of the used area.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Marker([u8; 16]);

impl Marker {
    /// The marker v17 writes: [`MODEL_MARKER`] followed by a NUL.
    #[must_use]
    pub const fn v17_model() -> Self {
        let mut bytes = [0; 16];
        let mut i = 0;
        while i < MODEL_MARKER.len() {
            bytes[i] = MODEL_MARKER[i];
            i += 1;
        }
        Self(bytes)
    }

    /// Wraps raw marker bytes.
    #[must_use]
    pub const fn from_raw(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// The stored bytes.
    #[must_use]
    pub const fn raw(&self) -> &[u8; 16] {
        &self.0
    }

    /// Whether this is exactly the v17 marker including its terminator.
    #[must_use]
    pub fn is_v17_model(&self) -> bool {
        *self == Self::v17_model()
    }
}

impl core::fmt::Debug for Marker {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(if self.is_v17_model() {
            "Marker(v17 model)"
        } else {
            "Marker(other)"
        })
    }
}

/// Sixteen opaque bytes (the `Cola0`/`Cola1` strings). They may identify the device, so the
/// content is never formatted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Opaque16([u8; 16]);

impl Opaque16 {
    /// Wraps raw bytes.
    #[must_use]
    pub const fn from_raw(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// The stored bytes. Treat as potentially identifying; do not log.
    #[must_use]
    pub const fn raw(&self) -> &[u8; 16] {
        &self.0
    }
}

impl core::fmt::Debug for Opaque16 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Opaque16(<16 bytes redacted>)")
    }
}

#[cfg(feature = "defmt")]
impl defmt::Format for Opaque16 {
    fn format(&self, f: defmt::Formatter<'_>) {
        defmt::write!(f, "Opaque16(<16 bytes redacted>)");
    }
}

macro_rules! sixteen {
    ($($name:ident),+) => {$(
        impl sealed::Sealed for $name {}

        impl Value for $name {
            const LEN: usize = 16;

            fn decode(bytes: &[u8]) -> Self {
                let mut raw = [0; 16];
                copy(&mut raw, bytes);
                Self(raw)
            }

            fn encode(&self, out: &mut [u8]) {
                copy(out, &self.0);
            }
        }
    )+};
}

sixteen!(Marker, Opaque16);

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::format;

    #[test]
    fn ranges_follow_the_v17_setters() {
        assert!(LedLevel::try_new(2).is_ok());
        assert_eq!(LedLevel::try_new(3), Err(OutOfRange { value: 3 }));
        assert!(ChildLock::try_new(1).is_ok() && ChildLock::try_new(2).is_err());
        assert!(FilterMaxTime::try_new(1999).is_err() && FilterMaxTime::try_new(6001).is_err());
        assert!(FilterMaxTime::try_new(2000).is_ok() && FilterMaxTime::try_new(6000).is_ok());
    }

    #[test]
    fn out_of_range_values_decode_unchanged() {
        let erased = LedLevel::decode(&[0xFF; 4]);
        assert_eq!(erased.raw(), u32::MAX);
        assert!(!erased.is_valid());
        let mut out = [0; 4];
        erased.encode(&mut out);
        assert_eq!(out, [0xFF; 4]);
    }

    #[test]
    fn codecs_never_panic_on_wrong_lengths() {
        assert_eq!(Speed::decode(&[1]).raw(), 1);
        assert_eq!(Speed::decode(&[1, 0, 0, 0, 9]).raw(), 1);
        Speed::from_raw(7).encode(&mut []);
        let mut short = [0; 2];
        Opaque16::decode(&[]).encode(&mut short);
        assert_eq!(short, [0; 2]);
    }

    #[test]
    fn opaque_and_marker_debug_never_show_content() {
        let text = format!(
            "{:?} {:?}",
            Opaque16::from_raw(*b"0123456789abcdef"),
            Marker::from_raw(*b"0123456789abcdef")
        );
        assert_eq!(text, "Opaque16(<16 bytes redacted>) Marker(other)");
    }
}
