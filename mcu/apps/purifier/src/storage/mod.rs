//! The control task owns Settings (settings.rs). It merges any input that
//! arrived during the startup read, then submits changes relative to the
//! decoded image. Only the worker in eeprom.rs programs and verifies pages.
//! filter.rs persists the account from outputs/filter.rs. tag_task.rs owns the reader, tag
//! authentication and writeback. An optional EEPROM mirror uses eeprom/filter.rs.
pub(crate) mod eeprom;
pub(crate) mod filter;
mod settings;
pub(crate) mod tag_task;
pub(crate) use settings::Settings;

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
