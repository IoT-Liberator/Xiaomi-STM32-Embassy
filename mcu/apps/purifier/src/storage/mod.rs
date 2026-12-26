//! Settings and filter persistence. eeprom.rs streams a full image while
//! settings.rs merges live commands. slots.rs restores the occupied prefix
//! before polling. Both use crates/purifier-storage/src/{layout,sync}.rs.
//! tag_task.rs owns the reader, tag authentication and writeback on every board.
#[cfg(hardware = "mb3")]
pub(crate) mod eeprom;
#[cfg(hardware = "mb3")]
pub(crate) mod filter;
#[cfg(hardware = "mb3")]
pub(crate) mod settings;
#[cfg(not(hardware = "mb3"))]
pub(crate) mod slots;
pub(crate) mod tag_task;
#[cfg(not(hardware = "mb3"))]
pub(crate) use slots::Storage;

/// Keep the decoded settings as the writeback baseline. After a contact
/// stop, restore a copy with power off, even if the last write was interrupted.
fn restorable(mut settings: purifier_core::Settings) -> purifier_core::Settings {
    if purifier_boards::boot_attempt::power_cancelled() {
        settings.power = false;
    }
    settings
}

/// NTAG page holding weighted seconds of filter use.
const USE_PAGE: u8 = 8;
/// First of four pages containing manufacturer, product, date and serial.
const INFO_PAGE: u8 = 4;
