//! Controller::restore_untouched in purifier-core/src/controller.rs keeps
//! preferences claimed by accepted commands during the boot read. The
//! settings.rs adapter keeps the decoded image as the writeback baseline.
//! Only the worker in eeprom.rs programs and verifies pages.
//! tag_task.rs owns the reader, authentication and tag writes. The filter
//! account in filter/account.rs submits optional EEPROM checkpoints through
//! filter_mirror.rs. The worker drains them in eeprom/filter_queue.rs.
//! Without a reader, runtime/segments/settings.rs persists the same wear
//! through crates/purifier-storage/src/segmented/filter.rs.
pub(crate) mod eeprom;
pub(crate) mod filter_mirror;
mod settings;
pub(crate) mod tag_task;
pub(crate) use settings::Settings;

/// Record a new climate bus outage when the installed settings map has a
/// persistent counter for it. An unreadable or foreign image stays untouched.
pub(crate) fn record_climate_outage() {
    eeprom::add_usage_counter(purifier_storage::layout::UsageCounter::ClimateBusOutages, 1);
}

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
