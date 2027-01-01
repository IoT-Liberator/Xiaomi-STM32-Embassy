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

/// Identification sequence authorized by the reader attachment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RfidProbe {
    /// Reset and identify a CLRC663-compatible reader.
    Clrc663,
    /// Probe the alternate reset polarity first, then CLRC663 if absent.
    AlternateThenClrc663,
}

/// Reader bus address and the probe sequence declared with its reset line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RfidReader {
    /// Physical controller and seven-bit I²C address.
    pub route: bus_config::I2cRoute,
    /// Safe identification sequence for this attachment.
    pub probe: RfidProbe,
}

impl Hardware {
    /// Fitted climate IC and conversion contract.
    pub const fn climate(self) -> Climate {
        self.board()
            .climate
            .expect("climate port required for this board adapter")
    }

    /// Presence or probing policy for the optional gas sensor.
    pub const fn gas_port(self) -> Option<GasPort> {
        self.board().gas
    }
}
