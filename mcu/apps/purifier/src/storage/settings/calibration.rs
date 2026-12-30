//! Apply accepted nominal RPM from the settings record to the motor controller.
use link_service::EepromValues;
use purifier_profiles::calibration::calibrated_speeds;

pub(super) fn apply_levels(ctl: &mut purifier_core::Controller, values: &EepromValues) {
    if let Some(levels) = values.calibration_level_rpm() {
        match calibrated_speeds(levels) {
            Some(table) => ctl.set_table(Some(table)),
            None => {
                defmt::warn!("nv: stored speeds do not make a valid table; kept the current one")
            }
        }
    }
}
