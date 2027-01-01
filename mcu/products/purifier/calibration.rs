//! Per-unit settings in nominal RPM. The selected motor supplies the safety
//! envelope. Timer resolution and property encodings are separate contracts.
use crate::wire::Product;
use purifier_core::profile::{Rpm, UnitSpeeds};

impl Product {
    /// Apply a complete set of accepted levels to the unit's own factory table.
    #[must_use]
    pub fn calibrated_speeds(&self, levels: [u16; 6]) -> Option<UnitSpeeds> {
        if !self.speeds.per_unit_calibration {
            return None;
        }
        let limits = self.motor.limits_for(self.speeds)?;
        self.speeds
            .speeds()?
            .with_calibrated_levels(levels, limits.minimum, limits.maximum)
    }

    /// Bound a direct Favorite request without changing its stored RPM or
    /// requiring support for per-unit Auto and Manual level calibration.
    #[must_use]
    pub fn bounded_favorite(&self, rpm: u16) -> Option<Rpm> {
        let limits = self.motor.limits_for(self.speeds)?;
        Some(Rpm::new(rpm)?.clamp(limits.minimum, limits.maximum))
    }
}
