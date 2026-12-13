//! Restoring and persisting the 3H EEPROM layout.
/// The stock values of a recognised EEPROM image.
pub(super) fn load_stock() -> Option<link_service::Stock> {
    use crate::nv::{Cell, value};
    let mut level = [0u32; 6];
    for (i, slot) in level.iter_mut().enumerate() {
        *slot = value(Cell::level_speed(i))?;
    }
    let mut cola = [0u8; 32];
    if let Some(image) = crate::nv::image() {
        for (half, field) in [eeprom_3h::fields::COLA0, eeprom_3h::fields::COLA1]
            .into_iter()
            .enumerate()
        {
            if let (Some(src), Some(dst)) = (
                image.get(field.range()),
                cola.get_mut(half * 16..half * 16 + 16),
            ) && src.len() == dst.len()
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

/// v17 mode word (`0x08018334`): 0 Auto, 1 Sleep, 2 level 3, 4 level 2, 5 level 1, 6 Favorite.
fn stock_mode(settings: purifier_core::Settings) -> u32 {
    use purifier_core::Mode;
    match settings.mode {
        Mode::Auto => 0,
        Mode::Sleep => 1,
        Mode::Favorite => 6,
        Mode::Manual => match settings.fan_level {
            1 => 5,
            2 => 4,
            _ => 2,
        },
    }
}

/// The settings v17 would start with from the EEPROM. Values v17 would not have written are
/// left at the boot defaults.
pub(super) fn restore_settings(ctl: &mut purifier_core::Controller, stock: &link_service::Stock) {
    use crate::nv::{Cell, value};
    use purifier_core::{Mode, Request};
    let mut requests: heapless_requests::List = heapless_requests::List::new();
    match value(Cell::MODE) {
        Some(0) => requests.push(Request::SetMode(Mode::Auto)),
        Some(1) => requests.push(Request::SetMode(Mode::Sleep)),
        Some(6) => requests.push(Request::SetMode(Mode::Favorite)),
        Some(code @ (2 | 4 | 5)) => {
            requests.push(Request::SetMode(Mode::Manual));
            requests.push(Request::SetFanLevel(match code {
                5 => 1,
                4 => 2,
                _ => 3,
            }));
        }
        _ => {}
    }
    if let Some(level) = value(Cell::LED_LEVEL).and_then(|v| u8::try_from(v).ok())
        && level <= purifier_core::BRIGHTNESS_MAX
    {
        requests.push(Request::SetBrightness(
            purifier_core::BRIGHTNESS_MAX - level,
        ));
    }
    for (cell, request) in [
        (
            Cell::CHILD_LOCK,
            Request::SetChildLock as fn(bool) -> Request,
        ),
        (Cell::BEEP, Request::SetBuzzer),
        (Cell::RUN_STATE, Request::SetPower),
    ] {
        match value(cell) {
            Some(0) => requests.push(request(false)),
            Some(1) => requests.push(request(true)),
            _ => {}
        }
    }
    if let Some(level) = link_service::stock::favorite_index(stock.favorite_rpm()) {
        requests.push(Request::SetFavoriteLevel(level));
    }
    for request in requests.iter() {
        let _ = ctl.apply(*request);
    }
    defmt::info!(
        "nv: settings restored power={} mode={} brightness={}",
        ctl.settings().power,
        stock_mode(ctl.settings()),
        ctl.settings().brightness
    );
}

/// Small fixed list of requests, without an allocator.
mod heapless_requests {
    pub struct List {
        items: [Option<purifier_core::Request>; 8],
        len: usize,
    }
    impl List {
        pub const fn new() -> Self {
            Self {
                items: [None; 8],
                len: 0,
            }
        }
        pub fn push(&mut self, request: purifier_core::Request) {
            if let Some(slot) = self.items.get_mut(self.len) {
                *slot = Some(request);
                self.len += 1;
            }
        }
        pub fn iter(&self) -> impl Iterator<Item = &purifier_core::Request> {
            self.items.iter().flatten()
        }
    }
}

/// Speeds from the stock values: the level speeds give sleep, the three manual levels and the
/// Auto steps (v17 speed index map, `0x08018514`), the favorite speed runs Favorite. Each
/// is kept inside the motor range; speeds outside 300–2200 rpm, or a table that does not
/// validate, leave the current one.
pub(super) fn apply_speeds(ctl: &mut purifier_core::Controller, stock: &link_service::Stock) {
    use purifier_core::SpeedTable;
    let Some(motor) = crate::motor_params() else {
        return;
    };
    let hz = |rpm: u32| -> u16 {
        let hz = u16::try_from(rpm / u32::from(board_3h::RPM_PER_HZ)).unwrap_or(u16::MAX);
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
    let mut raw = board_3h::stock_speed_table();
    raw.sleep_hz = hz(level[0]);
    raw.auto_no_reading_hz = raw.sleep_hz;
    raw.manual_hz = [hz(level[1]), hz(level[3]), hz(level[4])];
    let bands = stock.bands();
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

/// Whether the controller has a speed table (demand is zero without one).
fn table_ok(ctl: &purifier_core::Controller) -> bool {
    ctl.auto_no_reading_hz().is_some()
}

/// Curve anchors (§3.1) from the EEPROM values as they are now.
pub(super) fn curve_anchors(
    table_ok: bool,
) -> (
    [u16; purifier_core::curve::ANCHORS],
    Option<[u16; purifier_core::curve::ANCHORS]>,
) {
    use purifier_core::curve;
    let words = crate::nv::curve_words();
    let motor = crate::motor_params();
    // Simulation only: a synthetic EEPROM (threshold 75, the sleep speed rising evenly to the
    // highest motor command) in place of the stored words, and a qualified board,
    // so a host can drive the curve end to end.
    #[cfg(feature = "sim-curve-forced")]
    let words = {
        let sleep = u32::from(board_3h::speed_table().map_or(0, |t| t.sleep_hz));
        let max = u32::from(motor.map_or(0, |m| m.max_hz()));
        let step = max.saturating_sub(sleep) / 5;
        let mut rpm = [0u32; curve::ANCHORS];
        for (i, slot) in (0u32..).zip(rpm.iter_mut()) {
            *slot = sleep
                .saturating_add(step.saturating_mul(i))
                .saturating_mul(4);
        }
        let _ = words;
        Some((75, rpm))
    };
    (
        curve::anchor_x(words.map(|(threshold, _)| threshold)),
        curve::curve_active(curve::Activation {
            eeprom_ok: words.is_some(),
            table_ok,
            qualified: board_3h::CURVE_QUALIFIED || cfg!(feature = "sim-curve-forced"),
            // The EEPROM holds the level speeds in rpm; the speed table and the motor range
            // are in fan-clock Hz, a quarter of the rpm (390 rpm -> 97 Hz).
            level_speed: words.map(|(_, speeds)| speeds.map(|rpm| rpm / 4)),
            sleep_hz: board_3h::speed_table().map_or(0, |t| t.sleep_hz),
            min_hz: motor.map_or(0, |m| m.min_run_hz()),
            max_hz: motor.map_or(0, |m| m.max_hz()),
        }),
    )
}

/// Write a changed setting or stock value to the EEPROM, as v17's setters do, and apply what a
/// MIIO write changed. Values only read (and perhaps never valid) are not rewritten. Nothing
/// happens without a recognised image.
pub(super) fn persist(
    ctl: &mut purifier_core::Controller,
    link: &mut link_service::Front,
    favorite_seen: &mut u8,
    persisted: &mut Option<purifier_core::Settings>,
) {
    use crate::nv::{Cell, value, want};
    let settings = ctl.settings();
    let mut changed = link.take_stock_changed();
    if let Some(used) = link.take_filter_use() {
        crate::filter::set_use(used);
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
    if let Some(before) = persisted.replace(settings) {
        if stock_mode(before) != stock_mode(settings) {
            want(Cell::MODE, stock_mode(settings));
        }
        if before.brightness != settings.brightness {
            want(
                Cell::LED_LEVEL,
                u32::from(purifier_core::BRIGHTNESS_MAX.saturating_sub(settings.brightness)),
            );
        }
        for (old, new, cell) in [
            (before.power, settings.power, Cell::RUN_STATE),
            (before.child_lock, settings.child_lock, Cell::CHILD_LOCK),
            (before.buzzer, settings.buzzer, Cell::BEEP),
        ] {
            if old != new {
                want(cell, u32::from(new));
            }
        }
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
    // The curve reads the threshold and the level speeds from the cells just wanted.
    let (x, y) = curve_anchors(table_ok(ctl));
    ctl.set_curve_anchors(x, y);
    crate::filter::set_max_hours(stock.filter_max_h);
}
