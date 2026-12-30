//! Optional EEPROM persistence for the tag account in filter/account.rs.
//! The control task resolves reader and operator input before submitting
//! one reconciled UID and duration to eeprom/filter_queue.rs.
use super::eeprom::{self, Cell, FilterId};
use purifier::Appliance;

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
    if !eeprom::LAYOUT.mirrors_filter() {
        return;
    }
    if let Some((uid, used)) = app.take_filter_record() {
        match uid {
            Some(id) => eeprom::save_filter(id, used),
            None => eeprom::save_filter_use(used),
        }
    }
    if let Some(stats) = app.take_filter_statistics() {
        eeprom::add_use_time(stats.running_s);
        eeprom::add(Cell::PURIFY_VOLUME, stats.volume);
        eeprom::add(Cell::AQI_SUM, stats.aqi);
        eeprom::add(Cell::AQI_SAMPLES, 1);
    }
}
