//! Resolve settings before permitting a motor request. EEPROM access, staging
//! and verified writeback are in eeprom.rs. The calibration image on 3H is
//! restored with Controller::restore_untouched because commands can arrive
//! during the read. A mapped prefix is resolved before the first command.
//! The wire layouts are in crates/purifier-storage/src/layout.rs.
#[cfg(hardware = "mb3")]
mod calibration;
#[cfg(hardware = "mb3")]
pub(crate) use calibration::*;
#[cfg(not(hardware = "mb3"))]
mod prefix;
#[cfg(not(hardware = "mb3"))]
pub(crate) use prefix::Storage;
