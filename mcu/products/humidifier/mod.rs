//! Evaporative humidifier declarations. No physical water conversion, drive
//! limits, or qualified loader contract can be inferred from these settings.
use appliance::{Execution, Identity};
use humidifier_boards::Board;
use smartmi_link::{Dialect, Protocol};
pub mod resources;

pub mod ca4;

/// Partial specifications available to inspection tools.
pub const ALL: &[&ProductSpec] = &[&ca4::PRODUCT];

/// A humidifier with numeric radio properties and observable control requests.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProductSpec {
    /// Commercial identity and product selector.
    pub identity: Identity,
    /// Provisional board map.
    pub board: &'static Board,
    /// Scheduling of application requests.
    pub execution: Execution,
    /// Exact model identifier and independently observed radio versions.
    pub protocol: Protocol,
    /// Supported settings and reporting bounds.
    pub(crate) limits: Limits,
    /// Preferences and raw fields of the observed MCU application.
    pub(crate) observed: ReferenceProfile,
}

impl ProductSpec {
    pub(crate) const fn checked(self) -> Self {
        assert!(
            self.resolve_resources().is_ok(),
            "invalid observed board resource plan"
        );
        assert!(
            matches!(self.execution, Execution::Cooperative),
            "humidifier requires cooperative request processing"
        );
        assert!(
            matches!(self.protocol.dialect, Dialect::Numeric),
            "humidifier requires numeric MIoT properties"
        );
        let bounds = self.limits;
        let target = self.observed.target_humidity;
        assert!(
            bounds.min_humidity <= target
                && target <= bounds.max_humidity
                && bounds.max_humidity <= 100,
            "humidifier startup target must lie in the declared relative humidity range"
        );
        assert!(
            self.observed.brightness <= bounds.max_brightness,
            "humidifier startup brightness exceeds the panel range"
        );
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Limits {
    pub min_humidity: u8,
    pub max_humidity: u8,
    pub max_brightness: u8,
    pub max_water_raw: u8,
    pub max_speed_rpm: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ReferenceProfile {
    pub target_humidity: u8,
    pub brightness: u8,
    pub dry: bool,
    pub alarm: bool,
    pub auxiliary_byte: u8,
    pub auxiliary_word: u16,
    pub reserved_writes: &'static [(u16, u16)],
}
