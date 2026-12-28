//! Verified physical channels and the separate unitless control index.
//! Qualify new variants here from identity and protocol evidence. A nonzero
//! word is never evidence for a new channel.

use crate::{Kind, Reading};

/// Available channels in addition to the PM2.5 measurement.
/// The service 91 compatibility words are independent of this description.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// CF=1 PM1.0 mass concentration.
    pub pm1: bool,
    /// CF=1 PM10 mass concentration.
    pub pm10: bool,
    /// Sensor fan speed in the unit reported by the sensor.
    pub fan_speed: bool,
    /// Six particle count thresholds per 0.1 litre.
    pub counts: bool,
    /// Unitless coarse index for automatic speed and the display bar.
    pub coarse: bool,
}

impl Reading {
    /// The frame contains the format and version byte. Future layouts can
    /// refine the result without extending the set of wire headers.
    #[must_use]
    pub fn capabilities(&self) -> Capabilities {
        match self.kind() {
            Kind::H42 => Capabilities {
                pm1: true,
                pm10: true,
                fan_speed: true,
                counts: true,
                coarse: false,
            },
            Kind::H43 => Capabilities::default(),
            Kind::H44 => Capabilities {
                coarse: true,
                ..Capabilities::default()
            },
        }
    }

    /// Physical PM1.0 at CF=1, µg/m³, when the layout is known.
    #[must_use]
    pub fn physical_pm1(&self) -> Option<u16> {
        self.capabilities().pm1.then(|| self.word(0))
    }

    /// Physical PM10 at CF=1, µg/m³, from a frame with a known layout.
    /// A generic H44 header does not establish the concentration layout.
    #[must_use]
    pub fn physical_pm10(&self) -> Option<u16> {
        self.capabilities().pm10.then(|| self.word(2))
    }
    /// Speed of the sensor's own fan in sensor units. On the observed H42
    /// sensor, word 3 reached about 620 in operation and 0 at standstill.
    /// The standard Plantower layout puts atmospheric PM1.0 here.
    #[must_use]
    pub fn fan_speed(&self) -> Option<u16> {
        self.capabilities().fan_speed.then(|| self.word(3))
    }

    /// Counts above 0.3, 0.5, 1, 2.5, 5 and 10 µm per 0.1 litre.
    #[must_use]
    pub fn counts(&self) -> Option<[u16; 6]> {
        self.capabilities()
            .counts
            .then(|| core::array::from_fn(|i| self.word(i.saturating_add(6))))
    }
}

/// A coarse-particle index has no physical unit. Never report it as PM10.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoarseIndex(u8);

impl CoarseIndex {
    /// Apply the layout selector before any radio or product PM2.5 limits.
    #[must_use]
    pub fn from_frame(frame: &Reading) -> Option<Self> {
        if !frame.capabilities().coarse {
            return None;
        }
        Some(if frame.error() & 0x0f == 1 {
            Self::from_pair(frame.pm25(), frame.word(2))
        } else {
            Self::from_raw(frame.word(3))
        })
    }

    /// The difference rule for a single qualified sample, including H44
    /// selector 1. Never combine concentrations from different sensors.
    #[must_use]
    pub fn from_pair(pm25: u16, pm10: u16) -> Self {
        let difference = pm10.saturating_sub(pm25);
        Self::from_raw((u32::from(difference).saturating_mul(13) / 20) as u16)
    }

    /// Clamp a decoded index to its reported range.
    #[must_use]
    pub fn from_raw(value: u16) -> Self {
        Self(value.clamp(1, 100) as u8)
    }

    /// Index, 1 through 100.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}
