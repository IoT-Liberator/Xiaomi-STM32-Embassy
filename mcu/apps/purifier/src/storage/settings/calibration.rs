//! Apply accepted nominal RPM from the settings record to the motor controller.
use link_service::EepromValues;
use purifier_profiles::wire::product;

pub(super) fn apply_levels(ctl: &mut purifier_core::Controller, levels: [u32; 6]) {
    if let Some(levels) = EepromValues::calibration_level_rpm(levels) {
        match product(crate::MODEL).calibrated_speeds(levels) {
            Some(table) => ctl.set_table(Some(table)),
            None => {
                defmt::warn!("nv: stored speeds do not make a valid table; kept the current one")
            }
        }
    }
}
