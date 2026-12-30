//! Restore and stage the original v17 MIIO settings and lifetime counters.
use super::eeprom::{v17_counter, v17_value, want_v17};
use link_service::{EepromValues, HostLink};
use purifier_storage::layout::{V17Counter, mb3::Cell};

/// The stock values of a recognised EEPROM image.
pub(super) fn load(image: &[u8]) -> Option<EepromValues> {
    let mut level = [0u32; 6];
    for (i, slot) in level.iter_mut().enumerate() {
        *slot = v17_value(Cell::level_speed(i))?;
    }
    let mut cola = [0u8; 32];
    for (dst, range) in cola
        .as_chunks_mut::<16>()
        .0
        .iter_mut()
        .zip(purifier_storage::layout::mb3::COLA)
    {
        dst.copy_from_slice(image.get(range)?);
    }
    let signed = |cell| v17_value(cell).map(|v| i32::from_ne_bytes(v.to_ne_bytes()));
    Some(EepromValues {
        speeds: EepromValues::speeds_from(level, v17_value(Cell::FAVORITE_SPEED)?),
        filter_max_h: v17_value(Cell::FILTER_MAX)?,
        aqi_good: v17_value(Cell::AQI_GOOD)?,
        app_extra: signed(Cell::APP_EXTRA)?,
        country: signed(Cell::COUNTRY)?,
        temp_unit: signed(Cell::TEMP_UNIT)?,
        cola,
        hw_version: signed(Cell::HW_VERSION)?,
        i2c_errors: v17_counter(V17Counter::ClimateBusOutages)?,
        use_time_s: v17_counter(V17Counter::RunningSeconds)?,
        purify_volume: v17_counter(V17Counter::CleanedAir)?,
        aqi_sum: v17_counter(V17Counter::AqiSum)?,
        aqi_samples: v17_counter(V17Counter::AqiSamples)?,
    })
}

pub(super) struct Changes {
    pub values: EepromValues,
    pub levels: bool,
    pub filter_max: bool,
}

/// Fold MIIO updates into the same desired slots as controller requests.
/// The filter account maintains the running statistics independently.
pub(super) fn observe(
    link: &mut HostLink,
    favorite_level: Option<u8>,
    favorite_seen: &mut Option<u8>,
) -> Option<Changes> {
    let mut changed = link.take_eeprom_values_changed();
    let values = link.eeprom_values_mut()?;
    if favorite_level != *favorite_seen {
        *favorite_seen = favorite_level;
        // An explicit RPM belongs to the v17 record. Only a selected
        // preset can replace it with a level from the local controller.
        if let Some(level) = favorite_level
            && let Some(&rpm) = link_service::eeprom_values::FAVORITE_RPM.get(usize::from(level))
        {
            changed |= values.speeds[link_service::eeprom_values::SPEED_FAVORITE] != rpm;
            values.speeds[link_service::eeprom_values::SPEED_FAVORITE] = rpm;
        }
    }
    // The wear account stages statistics directly into the EEPROM cells.
    for (field, counter) in [
        (&mut values.use_time_s, V17Counter::RunningSeconds),
        (&mut values.purify_volume, V17Counter::CleanedAir),
        (&mut values.aqi_sum, V17Counter::AqiSum),
        (&mut values.aqi_samples, V17Counter::AqiSamples),
        (&mut values.i2c_errors, V17Counter::ClimateBusOutages),
    ] {
        if let Some(v) = v17_counter(counter) {
            *field = v;
        }
    }
    if !changed {
        return None;
    }
    let values = *values;
    let word = |v: i32| u32::from_ne_bytes(v.to_ne_bytes());
    let mut levels = false;
    for (i, rpm) in values.level_speeds().into_iter().enumerate() {
        levels |= want_v17(Cell::level_speed(i), rpm);
    }
    want_v17(Cell::FAVORITE_SPEED, values.favorite_rpm());
    let filter_max = want_v17(Cell::FILTER_MAX, values.filter_max_h);
    want_v17(Cell::AQI_GOOD, values.aqi_good);
    want_v17(Cell::APP_EXTRA, word(values.app_extra));
    want_v17(Cell::COUNTRY, word(values.country));
    want_v17(Cell::TEMP_UNIT, word(values.temp_unit));
    for (i, bytes) in values.cola.as_chunks::<4>().0.iter().enumerate() {
        want_v17(Cell::cola(i), u32::from_le_bytes(*bytes));
    }
    Some(Changes {
        values,
        levels,
        filter_max,
    })
}
