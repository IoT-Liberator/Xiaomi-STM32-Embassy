//! Numeric display contracts. The GPIO driver only transmits the resulting
//! 14-byte image, controller enable and intensity code.
use purifier_core::{BRIGHTNESS_MAX, EXTENDED_BRIGHTNESS_MAX};

/// A symbol occupies one bit in one display RAM byte.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Symbol {
    /// Byte offset.
    pub byte: u8,
    /// Bit mask within the byte.
    pub mask: u8,
}

/// Storage order of the three large particulate digits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParticleDigits {
    /// Even bytes 0 through 12 carry one segment each. Bits 0 to 2 select digits.
    EvenColumns,
    /// One byte per digit, hundreds first.
    Bytes([u8; 3]),
}

/// Two-digit readouts, tens first.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClimateDigits {
    /// Temperature in the selected display unit.
    pub temperature: [u8; 2],
    /// Relative humidity in percent.
    pub humidity: [u8; 2],
}

/// Only the identified positions may be lit. Unknown annunciators stay clear.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SegmentMap {
    /// PM2.5 readout, also used to show three dashes for Identify.
    pub particles: ParticleDigits,
    /// Independent of the presence of a climate sensor.
    pub climate: Option<ClimateDigits>,
    /// Auto mode.
    pub auto: Symbol,
    /// Sleep mode.
    pub sleep: Symbol,
    /// Favorite mode.
    pub favorite: Symbol,
    /// Cloud connection, when the icon exists.
    pub cloud: Option<Symbol>,
}

/// Conversion from nonzero user brightness to the controller's three-bit code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Intensity {
    /// Levels 1 through 8 select codes 0 through 7.
    EightSteps,
    /// Dim (including temporary wake) and bright use codes 1 and 3.
    TwoSteps,
}

impl Intensity {
    /// The local brightness key cycles through full, dim and off.
    pub const fn next(self, level: u8) -> u8 {
        let dim = match self {
            Self::EightSteps => 3,
            Self::TwoSteps => 1,
        };
        if level == self.maximum() {
            dim
        } else if level == dim {
            0
        } else {
            self.maximum()
        }
    }

    /// Largest accepted brightness setting.
    pub const fn maximum(self) -> u8 {
        match self {
            Self::EightSteps => EXTENDED_BRIGHTNESS_MAX,
            Self::TwoSteps => BRIGHTNESS_MAX,
        }
    }

    /// Controller setting on a lit display, including Identify.
    pub const fn code(self, level: u8) -> u8 {
        match self {
            Self::EightSteps => level.saturating_sub(1),
            Self::TwoSteps if level == self.maximum() => 3,
            Self::TwoSteps => 1,
        }
    }
}

/// What the controller receives when the presentation is dark.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Blanking {
    /// Zero the RAM and disable the controller.
    Disable,
    /// Keep the controller on with empty RAM and intensity code zero.
    Clear,
}

/// Product-specific display capabilities, independent of serialization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SegmentPanel {
    /// Symbol and digit positions.
    pub map: &'static SegmentMap,
    /// Accepted levels and controller codes.
    pub intensity: Intensity,
    /// Controller state when dark.
    pub blanking: Blanking,
}

/// Particulate readout and a cloud annunciator.
pub const PARTICLES: SegmentPanel = SegmentPanel {
    map: &SegmentMap {
        particles: ParticleDigits::EvenColumns,
        climate: None,
        auto: Symbol { byte: 6, mask: 8 },
        sleep: Symbol { byte: 8, mask: 8 },
        favorite: Symbol { byte: 10, mask: 8 },
        cloud: Some(Symbol { byte: 12, mask: 8 }),
    },
    intensity: Intensity::EightSteps,
    blanking: Blanking::Disable,
};

/// Particulate, temperature and humidity readouts.
pub const PARTICLES_AND_CLIMATE: SegmentPanel = SegmentPanel {
    map: &SegmentMap {
        particles: ParticleDigits::Bytes([12, 10, 8]),
        climate: Some(ClimateDigits {
            temperature: [6, 4],
            humidity: [2, 0],
        }),
        auto: Symbol {
            byte: 12,
            mask: 0x80,
        },
        sleep: Symbol { byte: 13, mask: 1 },
        favorite: Symbol {
            byte: 10,
            mask: 0x80,
        },
        cloud: None,
    },
    intensity: Intensity::TwoSteps,
    blanking: Blanking::Clear,
};
