//! Optional EEPROM persistence for the tag account in filter/account.rs.
//! The control task resolves reader and operator input before submitting
//! one reconciled UID and duration to eeprom/filter_queue.rs.
//!
//! On boot, eeprom.rs loads the image and settings.rs merges untouched
//! fields. restore() seeds ../filter/account.rs from the confirmed record.
//! observe() sends changes to eeprom/filter_queue.rs. The writer in eeprom.rs
//! drains that queue via persist_filter_use in
//! crates/purifier-storage/src/sync/filter_binding.rs. It commits the wear
//! before confirming a replacement UID. See write_verified in the adjacent
//! sync.rs for the byte comparison that acknowledges each page.
use super::eeprom::{self, FilterId};
use purifier::Appliance;
use purifier_storage::layout::UsageCounter;

/// Called once after the boot read, before the first reader observation.
pub fn restore(app: &mut Appliance) {
    let Some(used) = eeprom::filter_seed() else {
        return;
    };
    let id = eeprom::filter_id();
    let uid = match id {
        FilterId::Known(uid) => Some(uid),
        FilterId::Interrupted | FilterId::Unset => None,
    };
    app.restore_filter_mirror(uid, used, id == FilterId::Interrupted);
}

pub fn observe(app: &mut Appliance) {
    if eeprom::LAYOUT.mirrors_filter()
        && let Some((uid, used)) = app.take_filter_record()
    {
        match uid {
            Some(id) => eeprom::save_filter(id, used),
            None => eeprom::save_filter_use(used),
        }
    }
    if let Some(stats) = app.take_filter_statistics() {
        eeprom::add_usage_counter(UsageCounter::RunningSeconds, stats.running_s);
        eeprom::add_usage_counter(UsageCounter::CleanedAir, stats.volume);
        eeprom::add_usage_counter(UsageCounter::AqiSum, stats.aqi);
        eeprom::add_usage_counter(UsageCounter::AqiSamples, 1);
    }
}
