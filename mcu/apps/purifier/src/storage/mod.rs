//! Boot and persistence for preferences and filter wear.
//!
//! On boards with an EEPROM mirror, runtime/control.rs calls
//! filter_mirror::restore once after the verified boot read. It loads the
//! UID and accumulated seconds into ../filter/account.rs before tag events.
//! TagAccount::read reconciles the first readable tag against that record.
//! Checkpoints flow back through filter_mirror::observe and eeprom/filter_queue.rs.
//! Only eeprom.rs programs and verifies pages. tag_task.rs owns the reader.
//! Without a reader, runtime/segments/settings.rs persists the same wear
//! through crates/purifier-storage/src/segmented/filter.rs.
//!
//! For preferences, settings.rs keeps the decoded image as the writeback
//! baseline. Controller::restore_untouched in purifier-core/src/controller.rs
//! preserves commands already accepted while the read was in progress.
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
