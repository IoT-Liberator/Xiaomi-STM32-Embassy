//! Shared access rules for ordinary properties, single-packet verbs and reports.
//! The caller owns the session clock and supplies the facilities it actually runs.
//! An advertised service never grants diagnostic transmit permission.
use super::{EXTENSION_SERVICE, ParticleWords, capabilities as bit};
use crate::code;

/// Installed extension handlers. A segment display has no pairing page.
/// Audible Identify remains available without UI.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facilities {
    /// Can present a pairing code and timer.
    pub pairing_display: bool,
    /// The diagnostic monitor exists, independent of any transmit grant.
    pub diagnostic_monitor: bool,
    /// Local and remote observations have a session owner.
    pub external_air: bool,
}

impl Facilities {
    /// Installed capabilities independent of the last measurement.
    #[must_use]
    pub const fn base_mask(self) -> u16 {
        let mut bits = bit::IDENTIFY | bit::PROPERTY_RANGES;
        if self.pairing_display {
            bits |= bit::PAIRING_CODE | bit::WINDOW_INDICATOR;
        }
        if self.diagnostic_monitor {
            bits |= bit::PARTICLE_DIAGNOSTICS;
        }
        if self.external_air {
            bits |= bit::EXTERNAL_AIR | bit::FILTER_CARBON;
        }
        bits
    }

    /// GET 91:2 is available before negotiation. Stale readings have already
    /// been withdrawn. Identity can survive the expiry of a measurement.
    #[must_use]
    pub const fn mask(self, ready: bool, words: ParticleWords, serial: bool) -> u16 {
        let mut bits = self.base_mask();
        if ready {
            bits |= bit::CURVES | bit::CUSTOM_BEZIER;
        }
        if words.pm1.is_some() || words.pm10.is_some() {
            bits |= bit::PM1_PM10;
        }
        if words.sensor_fan.is_some() {
            bits |= bit::SENSOR_FAN;
        }
        if serial {
            bits |= bit::SENSOR_SERIAL;
        }
        bits
    }

    /// Ordinary property SET. Private commands take a separate session path.
    /// Diagnostic authorization still belongs to the monitor.
    ///
    /// # Errors
    /// Returns the property status for unavailable handlers, private pages
    /// or read-only addresses before a handler sees any payload.
    pub const fn write(self, piid: u16) -> Result<Property, i32> {
        let field = property(piid);
        match field {
            Property::Unknown => Err(code::UNKNOWN),
            Property::AirGet | Property::AirSet => Err(code::FAILED),
            Property::Pairing if !self.pairing_display => Err(code::UNKNOWN),
            Property::DiagnosticSet if !self.diagnostic_monitor => Err(code::UNKNOWN),
            Property::Pairing | Property::DiagnosticSet | Property::Identify | Property::Curve => {
                Ok(field)
            }
            _ => Err(code::NOT_WRITABLE),
        }
    }

    /// A valid probe and a live, unpaused observation service are both required.
    #[must_use]
    pub const fn air_allowed(self, probed: bool, update_hold: bool) -> bool {
        probed && self.external_air && !update_hold
    }
}

/// Numeric domains require both a successful probe and the range handler.
///
/// # Errors
/// Returns FAILED until probed, then UNKNOWN if no handler was advertised.
pub const fn range_access(probed: bool, mask: u16) -> Result<(), i32> {
    if !probed {
        Err(code::FAILED)
    } else if mask & bit::PROPERTY_RANGES == 0 {
        Err(code::UNKNOWN)
    } else {
        Ok(())
    }
}

/// Property operations. Binary GETs are filled only by the single-packet handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    /// Unassigned or reserved for another verb.
    Unknown,
    /// Handshake and advertised handlers.
    Version,
    /// Available features including live measurement fields.
    Capabilities,
    /// Combined current fault mask.
    Faults,
    /// Installed image extent and checksum.
    Image,
    /// Running application version and build.
    Firmware,
    /// Physical MCU identity if supplied.
    Uid,
    /// Reset cause and optional retained diagnostics.
    LastStop,
    /// Fine particle word.
    Pm1,
    /// Large particle word.
    Pm10,
    /// Particle module fan.
    SensorFan,
    /// Unitless coarse index.
    Coarse,
    /// Identified particle sensor serial.
    Serial,
    /// Recognized particle frame header.
    Kind,
    /// Native local concentration.
    Tvoc,
    /// Local response-equivalent estimate.
    EstimatedTvoc,
    /// Current curve, including its running values.
    CurveState,
    /// Auto policy revision.
    AirPolicy,
    /// Live filter setting.
    Carbon,
    /// Pairing code or window timer.
    Pairing,
    /// Audible or visual identification.
    Identify,
    /// Auto, Sleep or conditional settings.
    Curve,
    /// Single-property diagnostic GET.
    DiagnosticGet,
    /// Single-property diagnostic command.
    DiagnosticSet,
    /// Air pages. Capacity also accepts a solitary ordinary GET.
    AirGet,
    /// Private observation command.
    AirSet,
}

/// Sole property catalogue for both wire encoders. PIID 62 belongs to
/// `range_get` alone.
#[must_use]
pub const fn property(piid: u16) -> Property {
    match piid {
        1 => Property::Version,
        2 => Property::Capabilities,
        3 => Property::Faults,
        4 => Property::Image,
        super::FIRMWARE_VERSION_PIID => Property::Firmware,
        6 => Property::Uid,
        7 => Property::LastStop,
        10 => Property::Pm1,
        11 => Property::Pm10,
        12 => Property::SensorFan,
        13 => Property::Serial,
        14 => Property::Kind,
        15 => Property::Coarse,
        16 => Property::Tvoc,
        17 => Property::EstimatedTvoc,
        20 => Property::Pairing,
        21 => Property::Identify,
        30 => Property::CurveState,
        31..=33 => Property::Curve,
        40..=42 | 44 | 46 => Property::DiagnosticGet,
        43 | 45 => Property::DiagnosticSet,
        50 | 54..=56 | 58 => Property::AirGet,
        51..=53 | 57 | 59 => Property::AirSet,
        60 => Property::AirPolicy,
        63 => Property::Carbon,
        _ => Property::Unknown,
    }
}

/// Regular GETs have no access to private pages, single-packet responses
/// or write-only commands. An unassigned property has a distinct wire error.
///
/// # Errors
/// Returns `NOT_FOUND` for an unassigned ID and FAILED for an unavailable GET.
pub const fn read(piid: u16, mask: u16) -> Result<Property, i32> {
    match property(piid) {
        Property::Unknown => Err(code::NOT_FOUND),
        Property::AirPolicy if mask & bit::EXTERNAL_AIR == 0 => Err(code::FAILED),
        Property::Carbon if mask & bit::FILTER_CARBON == 0 => Err(code::FAILED),
        Property::Pairing
        | Property::Identify
        | Property::Curve
        | Property::AirGet
        | Property::AirSet
        | Property::DiagnosticGet
        | Property::DiagnosticSet => Err(code::FAILED),
        field => Ok(field),
    }
}

/// Shared report addresses. Particle fields form the tail of the numeric
/// report plan so a sensor change renews just this pair.
pub const FAULT_REPORT: (u16, u16) = (EXTENSION_SERVICE, 3);
/// Configuration and generation changes, independent of rolling readings.
pub const CURVE_REPORT: (u16, u16) = (EXTENSION_SERVICE, 30);
/// Only the two mass channels can generate particle notifications.
pub const PARTICLE_REPORT_IDS: [(u16, u16); 2] = [(EXTENSION_SERVICE, 10), (EXTENSION_SERVICE, 11)];
