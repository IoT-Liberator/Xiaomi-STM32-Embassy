//! Resolve settings before permitting a motor request. EEPROM access, staging
//! and scheduling are in eeprom.rs. Readback and retries live in
//! crates/purifier-storage/src/sync.rs. On 3H, reading the full image and
//! calibration twice takes about two seconds. full_image.rs merges settings
//! with Controller::restore_untouched to preserve commands during that read.
//! On the other OLED boards, prefix.rs restores the short mapped prefix
//! before polling the host, so those commands need no merge.
//! The wire layouts are in crates/purifier-storage/src/layout.rs.
#[cfg(hardware = "mb3")]
mod full_image;
#[cfg(hardware = "mb3")]
pub(crate) use full_image::*;
#[cfg(not(hardware = "mb3"))]
mod prefix;
#[cfg(not(hardware = "mb3"))]
pub(crate) use prefix::PrefixSettings;
