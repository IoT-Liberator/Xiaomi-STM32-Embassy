//! Physical sensors wired to the climate and reader buses. Display art,
//! EEPROM history, radio properties and motor speeds do not select a driver.
pub use drv_sht4x::Conversion as Sht4xConversion;

/// Installed temperature and humidity sensor and its I²C route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClimateSensor {
    /// Continuous SHT3x measurements.
    Sht3x(bus_config::I2cRoute),
    /// Single-shot SHT4x measurements.
    Sht4x {
        /// Physical controller and seven-bit I²C address.
        route: bus_config::I2cRoute,
        /// Driver timing and rounding for this attachment.
        conversion: Sht4xConversion,
    },
}

impl ClimateSensor {
    /// Common bus assignment for both acquisition protocols.
    pub const fn route(self) -> bus_config::I2cRoute {
        match self {
            Self::Sht3x(route) | Self::Sht4x { route, .. } => route,
        }
    }
}

/// Detection policy for a gas attachment. An optional probe does not establish its identity.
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
    Clrc663ResetHigh,
    /// Probe the alternate reset polarity first, then CLRC663 if absent.
    AlternateResetLowThenClrc663ResetHigh,
}

/// Reader bus address and the probe sequence declared with its reset line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RfidReader {
    /// Physical controller and seven-bit I²C address.
    pub route: bus_config::I2cRoute,
    /// Safe identification sequence for this attachment.
    pub probe: RfidProbe,
}

/// Gas attachment and the startup policy implied by its I²C role.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GasSensor {
    /// The controller and address used by the acquisition task.
    pub route: bus_config::I2cRoute,
    /// Require one successful probe or retry expected hardware.
    pub port: GasPort,
}
