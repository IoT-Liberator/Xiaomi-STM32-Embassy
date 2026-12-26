//! Restoring and persisting the 3H EEPROM layout.
//! Controller::restore_untouched in crates/purifier-core/src/controller.rs
//! preserves commands received during startup. The worker in eeprom.rs flushes
//! pending changes. In `runtime/control.rs`, `nv_handed_over` marks the first
//! comparison against restored settings. The common writer confirms
//! changes via sync_field and write_verified in crates/purifier-storage/src/sync.rs.
//! The initial read uses `load_verified` in crates/drivers/ee24/src/lib.rs.
use purifier_storage::layout::Stored;

/// The stock values of a recognised EEPROM image.
pub(crate) fn load_stock() -> Option<link_service::Stock> {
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
    Some(link_service::Stock {
        speeds: link_service::Stock::speeds_from(level, value(Cell::FAVORITE_SPEED)?),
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
pub(crate) fn restore_settings(
    ctl: &mut purifier_core::Controller,
) -> (purifier_core::Settings, bool) {
    let defaults = Stored::from_settings(purifier_boards::boot_settings());
    let saved = crate::storage::eeprom::image()
        .and_then(|image| Stored::decode(crate::MODEL, image, defaults))
        .unwrap_or(defaults)
        .settings;
    let favorite_requested = ctl.restore_untouched(saved);
    defmt::info!(
        "nv: settings restored power={} brightness={}",
        ctl.settings().power,
        ctl.settings().brightness
    );
    (saved, favorite_requested)
}

/// Speeds from the stock values: the level speeds give sleep, the three manual levels and the
/// Auto steps (v17 speed index map, `0x08018514`), the favorite speed runs Favorite. Each
/// is kept inside the motor range; speeds outside 300–2200 rpm, or a table that does not
/// validate, leave the current one.
pub(crate) fn apply_speeds(ctl: &mut purifier_core::Controller, stock: &link_service::Stock) {
    use purifier_core::SpeedTable;
    let Some(motor) = crate::motor::motor_params() else {
        return;
    };
    let hz = |rpm: u32| -> u16 {
        let hz = u16::try_from(rpm / u32::from(purifier_boards::RPM_PER_HZ)).unwrap_or(u16::MAX);
        hz.clamp(motor.min_run_hz(), motor.max_hz())
    };
    let level = stock.level_speeds();
    let in_range = |rpm: u32| {
        i32::try_from(rpm).is_ok_and(|rpm| link_service::stock::SPEED_RPM.contains(&rpm))
    };
    // A speed v17 would not have stored (a blank or foreign image) leaves the board's table.
    ctl.set_favorite_hz(in_range(stock.favorite_rpm()).then(|| hz(stock.favorite_rpm())));
    if !level.into_iter().all(in_range) {
        return;
    }
    let mut raw = purifier_boards::speed_table();
    raw.sleep_hz = hz(level[0]);
    raw.auto_no_reading_hz = raw.sleep_hz;
    raw.manual_hz = [hz(level[1]), hz(level[3]), hz(level[4])];
    // A threshold the original would not take leaves its default, not a table without order.
    let good = i32::try_from(stock.aqi_good).unwrap_or(i32::MAX);
    let bands = if link_service::Stock::aqi_good_ok(good) {
        stock.bands()
    } else {
        link_service::stock::STOCK_BANDS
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
/// advances `Storage::confirmed` only after a successful read-back.
/// A field that was only read may be invalid and must remain untouched.
pub(crate) fn stage_changes(
    ctl: &mut purifier_core::Controller,
    link: &mut link_service::Front,
    favorite_seen: &mut u8,
    settings_baseline: &mut Option<purifier_core::Settings>,
) {
    use crate::storage::eeprom::{Cell, value, want};
    let settings = ctl.settings();
    let mut changed = link.take_stock_changed();
    if let Some(used) = link.take_filter_use() {
        crate::storage::filter::set_use(used);
    }
    let Some(stock) = link.stock_mut() else {
        return;
    };
    if settings.favorite_level != *favorite_seen {
        *favorite_seen = settings.favorite_level;
        if let Some(&rpm) = link_service::stock::FAVORITE_RPM.get(usize::from(*favorite_seen)) {
            changed |= stock.speeds[link_service::stock::SPEED_FAVORITE] != rpm;
            stock.speeds[link_service::stock::SPEED_FAVORITE] = rpm;
        }
    }
    // The statistics are counted by the filter task straight into the EEPROM cells.
    for (field, cell) in [
        (&mut stock.use_time_s, Cell::USE_TIME),
        (&mut stock.purify_volume, Cell::PURIFY_VOLUME),
        (&mut stock.aqi_sum, Cell::AQI_SUM),
        (&mut stock.aqi_samples, Cell::AQI_SAMPLES),
        (&mut stock.i2c_errors, Cell::I2C_ERRORS),
    ] {
        if let Some(v) = value(cell) {
            *field = v;
        }
    }
    let stock = *stock;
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
    for (i, rpm) in stock.level_speeds().into_iter().enumerate() {
        want(Cell::level_speed(i), rpm);
    }
    want(Cell::FAVORITE_SPEED, stock.favorite_rpm());
    want(Cell::FILTER_MAX, stock.filter_max_h);
    want(Cell::AQI_GOOD, stock.aqi_good);
    want(Cell::APP_EXTRA, word(stock.app_extra));
    want(Cell::COUNTRY, word(stock.country));
    want(Cell::TEMP_UNIT, word(stock.temp_unit));
    for (i, bytes) in stock.cola.as_chunks::<4>().0.iter().enumerate() {
        want(Cell::cola(i), u32::from_le_bytes(*bytes));
    }
    apply_speeds(ctl, &stock);
    crate::storage::filter::set_max_hours(stock.filter_max_h);
}
