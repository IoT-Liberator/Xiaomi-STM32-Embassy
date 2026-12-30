//! Optional EEPROM persistence for the tag account in filter/account.rs.
//! The control task resolves reader and operator input before submitting
//! one reconciled UID and duration to eeprom/filter_queue.rs.
use super::eeprom::{self, FilterId};
use purifier::Appliance;
use purifier_storage::layout::V17Counter;

/// Called once after the boot read, before the first reader observation.
pub fn restore(app: &mut Appliance) {
    let Some((used, max)) = eeprom::filter_seed() else {
        return;
    };
    let id = eeprom::filter_id();
    let uid = match id {
        FilterId::Known(uid) => Some(uid),
        FilterId::Interrupted | FilterId::Unset => None,
    };
    app.restore_filter_mirror(uid, used, max, id == FilterId::Interrupted);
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
    if eeprom::LAYOUT.has_v17_settings()
        && let Some(stats) = app.take_filter_statistics()
    {
        eeprom::add_v17_counter(V17Counter::RunningSeconds, stats.running_s);
        eeprom::add_v17_counter(V17Counter::CleanedAir, stats.volume);
        eeprom::add_v17_counter(V17Counter::AqiSum, stats.aqi);
        eeprom::add_v17_counter(V17Counter::AqiSamples, 1);
    }
}
