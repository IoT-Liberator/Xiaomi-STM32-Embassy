//! Adapt the full settings records to the host view and normalize updates.
use super::eeprom::{record_value, stage_record, usage_counter};
use link_service::{EepromValues, HostLink};
use purifier_storage::layout::{Layout, UsageCounter, full_records::Cell};

/// Decode the region's stored display unit. The full record treats every
/// raw value except 1 as Celsius, including erased or invalid data.
pub(super) fn temperature_unit(layout: Layout, raw: Option<u32>) -> Option<bool> {
    if layout.record_slot(Cell::TEMP_UNIT).is_some() {
        raw.map(|value| value == 1)
    } else {
        match raw {
            Some(1) => Some(false),
            Some(2) => Some(true),
            _ => None,
        }
    }
}

pub(super) fn encode_temperature_unit(layout: Layout, fahrenheit: bool) -> u32 {
    u32::from(fahrenheit) + u32::from(layout.record_slot(Cell::TEMP_UNIT).is_none())
}

/// The stock values of a recognised EEPROM image.
pub(super) fn load(image: &[u8]) -> Option<EepromValues> {
    let level = super::eeprom::level_speeds()?;
    let mut cola = [0u8; 32];
    for (dst, range) in cola
        .as_chunks_mut::<16>()
        .0
        .iter_mut()
        .zip(purifier_storage::layout::full_records::COLA)
    {
        dst.copy_from_slice(image.get(range)?);
    }
    let signed = |cell| record_value(cell).map(|v| i32::from_ne_bytes(v.to_ne_bytes()));
    Some(EepromValues {
        speeds: EepromValues::speeds_from(level, record_value(Cell::FAVORITE_SPEED)?),
        filter_max_h: super::eeprom::filter_max_hours()?,
        aqi_good: record_value(Cell::AQI_GOOD)?,
        app_extra: signed(Cell::APP_EXTRA)?,
        country: signed(Cell::COUNTRY)?,
        temp_unit: signed(Cell::TEMP_UNIT)?,
        cola,
        hw_version: signed(Cell::HW_VERSION)?,
        i2c_errors: usage_counter(UsageCounter::ClimateBusOutages)?,
        use_time_s: usage_counter(UsageCounter::RunningSeconds)?,
        purify_volume: usage_counter(UsageCounter::CleanedAir)?,
        aqi_sum: usage_counter(UsageCounter::AqiSum)?,
        aqi_samples: usage_counter(UsageCounter::AqiSamples)?,
    })
}

pub(super) struct Changes {
    pub levels: bool,
    pub filter_max: bool,
    pub temperature_unit: bool,
}

/// Fold MIIO updates into the same desired slots as controller requests.
/// The filter account maintains the running statistics independently.
pub(super) fn observe(link: &mut HostLink) -> Option<Changes> {
    let changed = link.take_eeprom_values_changed();
    let values = link.eeprom_values_mut()?;
    // The wear account stages statistics directly into the EEPROM cells.
    for (field, counter) in [
        (&mut values.use_time_s, UsageCounter::RunningSeconds),
        (&mut values.purify_volume, UsageCounter::CleanedAir),
        (&mut values.aqi_sum, UsageCounter::AqiSum),
        (&mut values.aqi_samples, UsageCounter::AqiSamples),
        (&mut values.i2c_errors, UsageCounter::ClimateBusOutages),
    ] {
        if let Some(v) = usage_counter(counter) {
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
        levels |= stage_record(Cell::level_speed(i), rpm);
    }
    let filter_max = stage_record(Cell::FILTER_MAX, values.filter_max_h);
    stage_record(Cell::AQI_GOOD, values.aqi_good);
    stage_record(Cell::APP_EXTRA, word(values.app_extra));
    // The local preferences own these requests after wire validation.
    // Compare each raw record independently: an unrelated wire edit
    // must not erase a local preference or rewrite an erased sentinel.
    if record_value(Cell::COUNTRY).is_some_and(|raw| raw != word(values.country)) {
        link.model_state.country = Some(values.country);
    }
    let temperature_unit =
        record_value(Cell::TEMP_UNIT).is_some_and(|raw| raw != word(values.temp_unit));
    if temperature_unit {
        link.model_state.fahrenheit = values.temp_unit == 1;
        link.model_state.unit_unset = false;
    }
    for (i, bytes) in values.cola.as_chunks::<4>().0.iter().enumerate() {
        stage_record(Cell::cola(i), u32::from_le_bytes(*bytes));
    }
    Some(Changes {
        levels,
        filter_max,
        temperature_unit,
    })
}
