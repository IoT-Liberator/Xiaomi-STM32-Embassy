//! Restoring and persisting the 3H EEPROM layout.
//! Controller::restore_untouched in crates/purifier-core/src/controller.rs
//! preserves commands received during startup. The worker in eeprom.rs flushes
//! pending changes. The saved baseline allows the first
//! comparison against restored settings. The common writer confirms
//! changes via sync_field and write_verified in crates/purifier-storage/src/sync.rs.
//! The initial read uses `load_verified` in crates/drivers/ee24/src/lib.rs.
use purifier_storage::layout::Stored;

/// The stock values of a recognised EEPROM image.
fn load_eeprom_values() -> Option<link_service::EepromValues> {
    use crate::storage::eeprom::{Cell, value};
    let mut level = [0u32; 6];
    for (i, slot) in level.iter_mut().enumerate() {
        *slot = value(Cell::level_speed(i))?;
    }
    let mut cola = [0u8; 32];
    if let Some(image) = crate::storage::eeprom::image() {
        for (half, range) in purifier_storage::layout::mb3::COLA.into_iter().enumerate() {
            if let (Some(src), Some(dst)) =
                (image.get(range), cola.get_mut(half * 16..half * 16 + 16))
                && src.len() == dst.len()
            {
                dst.copy_from_slice(src);
            }
        }
    }
    let signed = |cell| value(cell).map(|v| i32::from_ne_bytes(v.to_ne_bytes()));
    Some(link_service::EepromValues {
        speeds: link_service::EepromValues::speeds_from(level, value(Cell::FAVORITE_SPEED)?),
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

/// A missing marker or an unavailable device leaves the boot defaults in effect.
fn restore_settings(ctl: &mut purifier_core::Controller) -> (purifier_core::Settings, bool) {
    let defaults = Stored::from_settings(purifier_boards::boot_settings());
    let saved = crate::storage::eeprom::image()
        .and_then(|image| Stored::decode(crate::MODEL, image, defaults))
        .unwrap_or(defaults)
        .settings;
    let favorite_requested = ctl.restore_untouched(crate::storage::restorable(saved));
    defmt::info!(
        "nv: settings restored power={} brightness={}",
        ctl.settings().power,
        ctl.settings().brightness
    );
    (saved, favorite_requested)
}

/// Speeds from the stock values: the level speeds give sleep, the three manual levels and the
/// Auto steps (mapped as in v17), the favorite speed runs Favorite. Each
/// is kept inside the motor range; speeds outside 300–2200 rpm, or a table that does not
/// validate, leave the current one.
fn apply_speeds(ctl: &mut purifier_core::Controller, values: &link_service::EepromValues) {
    use purifier_core::SpeedTable;
    let Some(motor) = crate::motor::motor_params() else {
        return;
    };
    let hz = |rpm: u32| -> u16 {
        let hz = u16::try_from(rpm / u32::from(purifier_boards::RPM_PER_HZ)).unwrap_or(u16::MAX);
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
    let mut raw = purifier_boards::speed_table();
    raw.sleep_hz = hz(level[0]);
    raw.auto_no_reading_hz = raw.sleep_hz;
    raw.manual_hz = [hz(level[1]), hz(level[3]), hz(level[4])];
    // A threshold the original would not take leaves its default, not a table without order.
    let good = i32::try_from(values.aqi_good).unwrap_or(i32::MAX);
    let bands = if link_service::EepromValues::aqi_good_ok(good) {
        values.bands()
    } else {
        purifier_boards::STOCK_PM25_BANDS
    };
    for (i, step) in raw.auto_steps.iter_mut().enumerate() {
        step.hz = level.get(i).map_or(step.hz, |&rpm| hz(rpm));
        if let Some(limit) = i.checked_sub(1).and_then(|b| bands.get(b)) {
            step.pm25_at_least = limit.saturating_add(1);
        }
    }
    match SpeedTable::new(raw, motor) {
        Some(table) => ctl.set_table(Some(table)),
        None => defmt::warn!("nv: stored speeds do not make a valid table; kept the current one"),
    }
}

/// Stage changed settings and apply stock values received over MIIO.
/// `settings_baseline` suppresses duplicate requests. The EEPROM worker
/// advances `purifier_storage::Storage::confirmed` only after a successful read-back.
/// A field that was only read may be invalid and must remain untouched.
fn stage_changes(
    ctl: &mut purifier_core::Controller,
    link: &mut link_service::HostLink,
    favorite_seen: &mut u8,
    settings_baseline: &mut Option<purifier_core::Settings>,
) {
    use crate::storage::eeprom::{Cell, value, want};
    let settings = ctl.settings();
    let mut changed = link.take_eeprom_values_changed();
    if let Some(used) = link.take_filter_use() {
        crate::storage::filter::set_use(used);
    }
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
    // The statistics are counted by the filter task straight into the EEPROM cells.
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
    if let Some(before) = settings_baseline.replace(settings) {
        Stored::from_settings(settings).changes(
            crate::MODEL,
            &Stored::from_settings(before),
            crate::storage::eeprom::want_slot,
        );
    }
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
    crate::storage::filter::set_max_hours(values.filter_max_h);
}

/// The startup read and the first write share a baseline. A command arriving
/// during the read must take precedence even when it selects a default.
#[derive(Default)]
pub(crate) struct FullImageSettings {
    baseline: Option<purifier_core::Settings>,
    favorite: u8,
}

impl FullImageSettings {
    pub(crate) fn restore_ready(&mut self, app: &mut purifier::Appliance) -> bool {
        if self.baseline.is_none()
            && !matches!(
                crate::storage::eeprom::state(),
                crate::storage::eeprom::NvState::Pending
            )
        {
            // The first persistence pass compares against the decoded image,
            // so accepted host and panel commands during the read are saved.
            let (saved, favorite_requested) = restore_settings(app.controller_mut());
            self.baseline = Some(saved);
            if let Some(values) = load_eeprom_values() {
                apply_speeds(app.controller_mut(), &values);
                // Even a command selecting the boot default can replace
                // a custom RPM that has no favorite index.
                self.favorite = if favorite_requested {
                    u8::MAX
                } else {
                    saved.favorite_level
                };
                app.link_mut().set_eeprom_values(Some(values));
            }
        }

        self.baseline.is_some()
    }

    pub(crate) fn observe(&mut self, app: &mut purifier::Appliance) {
        let (ctl, link) = app.controls();
        stage_changes(ctl, link, &mut self.favorite, &mut self.baseline);
    }
}
