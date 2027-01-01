//! Optional EEPROM persistence for the filter tag. Paths start in
//! mcu/apps/purifier/src unless a crate is named explicitly.
//!
//! 1. Boot: runtime/control.rs calls `Settings::advance` in storage/mod.rs.
//!    Once the image is ready, settings.rs merges untouched fields. `restore()`
//!    seeds the account from the verified record before reader events.
//! 2. Control: runtime/control.rs calls `apply()`. Through air_control.rs
//!    and lib.rs it reaches `account_filter` in filter/mod.rs. `TagAccount::step`
//!    in filter/account.rs reconciles tag identity and usage.
//! 3. Checkpoint: once startup resolves, `apply()` submits the reader action
//!    via storage/tag_task.rs and calls `Settings::checkpoint_filter`. This
//!    calls `observe()` below to queue the reconciled UID and wear.
//! 4. Write: the eeprom.rs worker calls `filter_queue::flush` in
//!    eeprom/filter_queue.rs. It hands the pending record to
//!    `persist_filter_use` in mcu/crates/purifier-storage/src/sync/filter_binding.rs.
//! 5. Confirm: `Storage::write_verified` in the adjacent sync.rs compares
//!    each page with its readback before acknowledging the write. Wear
//!    is committed before the replacement UID is confirmed.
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
