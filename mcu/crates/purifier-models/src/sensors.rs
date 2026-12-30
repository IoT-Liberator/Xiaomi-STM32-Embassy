//! Physical sensors wired to the climate and reader buses. Display art,
//! EEPROM history, radio properties and motor speeds do not select a driver.
use crate::Hardware;

/// Acquisition and conversion specified by the temperature/humidity IC.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Climate {
    /// Continuous SHT3x measurements.
    Periodic,
    /// Single-shot SHT4x with milli-unit conversion.
    MilliUnits,
    /// Single-shot SHT4x with whole-percent humidity.
    WholePercent,
}

/// An SGP30 on the climate bus.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GasPort {
    /// Require a positive feature probe. An empty footprint stays idle.
    Optional,
    /// The fitted sensor may be silent during startup. Retry identification.
    Fitted,
}

impl Hardware {
    /// Temperature and humidity conversion for the bus.
    #[must_use]
    pub const fn climate(self) -> Climate {
        match self {
            Self::Mb3 | Self::Za1 => Climate::Periodic,
            Self::Meb1 => Climate::MilliUnits,
            Self::Mb5 | Self::Vb4 => Climate::WholePercent,
        }
    }

    /// Probe policy, independent of whether the EEPROM can store a baseline.
    #[must_use]
    pub const fn gas_port(self) -> Option<GasPort> {
        match self {
            Self::Za1 => Some(GasPort::Fitted),
            Self::Meb1 => Some(GasPort::Optional),
            Self::Mb3 | Self::Mb5 | Self::Vb4 => None,
        }
    }

    /// A second reader can occupy address 0x28 with opposite reset polarity.
    #[must_use]
    pub const fn alternate_reader(self) -> bool {
        matches!(self, Self::Meb1)
    }
}
