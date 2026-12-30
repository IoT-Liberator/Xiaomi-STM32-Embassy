//! Optional whole-Hz motor calibration and the associated MIIO words.
//! Store the unrounded RPM on the wire and in EEPROM. Quantize only the
//! drive command. Invalid values leave the reference calibration intact.
use super::eeprom::{Cell, value, want};
use link_service::EepromValues;
use purifier::Appliance;
use purifier_profiles::whole_hz;

/// The stock values of a recognised EEPROM image.
pub(super) fn load(image: &[u8]) -> Option<EepromValues> {
    let mut level = [0u32; 6];
    for (i, slot) in level.iter_mut().enumerate() {
        *slot = value(Cell::level_speed(i))?;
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
    let signed = |cell| value(cell).map(|v| i32::from_ne_bytes(v.to_ne_bytes()));
    Some(EepromValues {
        speeds: EepromValues::speeds_from(level, value(Cell::FAVORITE_SPEED)?),
        filter_max_h: value(Cell::FILTER_MAX)?,
        aqi_good: value(Cell::AQI_GOOD)?,
        app_extra: signed(Cell::APP_EXTRA)?,
        country: signed(Cell::COUNTRY)?,
        temp_unit: signed(Cell::TEMP_UNIT)?,
        cola,
        hw_version: signed(Cell::HW_VERSION)?,
        i2c_errors: value(Cell::I2C_ERRORS)?,
        use_time_s: value(Cell::USE_TIME)?,
        purify_volume: value(Cell::PURIFY_VOLUME)?,
        aqi_sum: value(Cell::AQI_SUM)?,
        aqi_samples: value(Cell::AQI_SAMPLES)?,
    })
}

/// Keep the unit's original levels for Sleep and Manual. Auto scales to
/// the first and last RPM values. Invalid levels leave the current table intact.
pub(super) fn apply_speeds(ctl: &mut purifier_core::Controller, values: &EepromValues) {
    use purifier_core::SpeedTable;
    let Some(motor) = whole_hz::validated_motor() else {
        return;
    };
    let hz = |rpm: u32| -> u16 {
        let hz = u16::try_from(rpm / u32::from(purifier_core::profile::Rpm::RPM_PER_HZ))
            .unwrap_or(u16::MAX);
        hz.clamp(motor.min_run_hz(), motor.max_hz())
    };
    let level = values.level_speeds();
    let in_range = |rpm: u32| {
        i32::try_from(rpm).is_ok_and(|rpm| link_service::eeprom_values::SPEED_RPM.contains(&rpm))
    };
    // A speed v17 would not have stored (a blank or foreign image) leaves the board's table.
    ctl.set_favorite_hz(in_range(values.favorite_rpm()).then(|| hz(values.favorite_rpm())));
    if !level.into_iter().all(in_range) {
        return;
    }
    let mut raw = whole_hz::speed_table();
    raw.indicator_limits = purifier_core::indicator::mb3_pm25_limits(Some(values.aqi_good));
    // Each level has passed the 300–2200 RPM check above.
    match SpeedTable::from_level_rpm(raw, motor, level.map(|rpm| rpm as u16)) {
        Some(table) => ctl.set_table(Some(table)),
        None => defmt::warn!("nv: stored speeds do not make a valid table; kept the current one"),
    }
}

/// Fold MIIO updates into the same desired slots as controller requests.
/// The filter account maintains the running statistics independently.
pub(super) fn observe(app: &mut Appliance, favorite_seen: &mut u8) {
    let (ctl, link) = app.controls();
    let settings = ctl.settings();
    let mut changed = link.take_eeprom_values_changed();
    let Some(values) = link.eeprom_values_mut() else {
        return;
    };
    if settings.favorite_level != *favorite_seen {
        *favorite_seen = settings.favorite_level;
        if let Some(&rpm) =
            link_service::eeprom_values::FAVORITE_RPM.get(usize::from(*favorite_seen))
        {
            changed |= values.speeds[link_service::eeprom_values::SPEED_FAVORITE] != rpm;
            values.speeds[link_service::eeprom_values::SPEED_FAVORITE] = rpm;
        }
    }
    // The wear account stages statistics directly into the EEPROM cells.
    for (field, cell) in [
        (&mut values.use_time_s, Cell::USE_TIME),
        (&mut values.purify_volume, Cell::PURIFY_VOLUME),
        (&mut values.aqi_sum, Cell::AQI_SUM),
        (&mut values.aqi_samples, Cell::AQI_SAMPLES),
        (&mut values.i2c_errors, Cell::I2C_ERRORS),
    ] {
        if let Some(v) = value(cell) {
            *field = v;
        }
    }
    let values = *values;
    if !changed {
        return;
    }
    let word = |v: i32| u32::from_ne_bytes(v.to_ne_bytes());
    for (i, rpm) in values.level_speeds().into_iter().enumerate() {
        want(Cell::level_speed(i), rpm);
    }
    want(Cell::FAVORITE_SPEED, values.favorite_rpm());
    want(Cell::FILTER_MAX, values.filter_max_h);
    want(Cell::AQI_GOOD, values.aqi_good);
    want(Cell::APP_EXTRA, word(values.app_extra));
    want(Cell::COUNTRY, word(values.country));
    want(Cell::TEMP_UNIT, word(values.temp_unit));
    for (i, bytes) in values.cola.as_chunks::<4>().0.iter().enumerate() {
        want(Cell::cola(i), u32::from_le_bytes(*bytes));
    }
    apply_speeds(ctl, &values);
    app.set_filter_max(values.filter_max_h);
}
