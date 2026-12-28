//! settings/full_image.rs loads the 3H image while commands can still arrive.
//! Controller in crates/purifier-core/src/controller.rs tracks requested fields
//! and restores only those untouched during startup.
//! settings/prefix.rs restores the other OLED boards before accepting commands.
//! eeprom.rs schedules the reads and writes for both layouts.
//! crates/purifier-storage/src/sync.rs verifies writes by reading them back.
//! tag_task.rs owns the reader, tag authentication and writeback on every board.
pub(crate) mod eeprom;
#[cfg(hardware = "mb3")]
pub(crate) mod filter;
pub(crate) mod settings;
pub(crate) mod tag_task;
#[cfg(not(hardware = "mb3"))]
pub(crate) use settings::PrefixSettings;

/// Keep the decoded settings as the writeback baseline. After a contact
/// stop, restore a copy with power off, even if the last write was interrupted.
fn restorable(mut settings: purifier_core::Settings) -> purifier_core::Settings {
    if purifier_boards::retained_state::power_cancelled() {
        settings.power = false;
    }
    settings
}

/// NTAG page holding weighted seconds of filter use.
const USE_PAGE: u8 = 8;
/// First of four pages containing manufacturer, product, date and serial.
const INFO_PAGE: u8 = 4;
