//! Per-unit motor calibration from the 3H settings memory.
use crate::{MB3, motor::MB3_LIMITS};
use purifier_core::profile::{Rpm, UnitSpeeds};

/// Apply the six nominal RPM levels accepted by the settings reader.
#[must_use]
pub fn calibrated_speeds(levels: [u16; 6]) -> Option<UnitSpeeds> {
    MB3.speeds()?
        .with_calibrated_levels(levels, MB3_LIMITS.minimum, MB3_LIMITS.maximum)
}

/// Clamp the Favorite setting accepted by the wire or storage reader to the
/// drive envelope. The caller retains the original RPM setting for storage.
#[must_use]
pub fn calibrated_favorite(rpm: u16) -> Option<Rpm> {
    let rpm = Rpm::new(rpm)?;
    Some(rpm.clamp(MB3_LIMITS.minimum, MB3_LIMITS.maximum))
}
