//! Settings and speeds between the memory of the 3H and the controller.
use super::{Three, board, inverted};
use eeprom_3h::Cell;
use link_service::{Stock, stock};
use purifier_core::{BRIGHTNESS_MAX, Mode, Request, Settings, SpeedTable};

/// Cleaned air in `seconds` at a clock, nothing at a speed outside the original's list. The
/// list is in rpm, four per hertz, rounded down to the clock.
pub(super) fn cleaned_air(seconds: u32, hz: u32) -> u32 {
    let rpm = stock::FAVORITE_RPM
        .iter()
        .copied()
        .find(|rpm| rpm / u32::from(board::RPM_PER_HZ) == hz);
    Stock::volume_for(seconds, rpm.unwrap_or(0))
}

/// The original's word: 0 Auto, 1 Sleep, 2 level 3, 4 level 2, 5 level 1, 6 Favorite.
fn mode_word(settings: Settings) -> u32 {
    match (settings.mode, settings.fan_level) {
        (Mode::Auto, _) => 0,
        (Mode::Sleep, _) => 1,
        (Mode::Favorite, _) => 6,
        (Mode::Manual, 1) => 5,
        (Mode::Manual, 2) => 4,
        (Mode::Manual, _) => 2,
    }
}

const fn signed(word: u32) -> i32 {
    word.cast_signed()
}

impl Three {
    /// The original's values of a recognised memory.
    pub(super) fn load_stock(&self) -> Option<Stock> {
        let value = |cell| self.words.value(cell);
        let mut level = [0; 6];
        for (i, speed) in level.iter_mut().enumerate() {
            *speed = value(Cell::level_speed(i))?;
        }
        let mut cola = [0; 32];
        for (i, bytes) in cola.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *bytes = value(Cell::cola(i))?.to_le_bytes();
        }
        Some(Stock {
            speeds: Stock::speeds_from(level, value(Cell::FAVORITE_SPEED)?),
            filter_max_h: value(Cell::FILTER_MAX)?,
            aqi_good: value(Cell::AQI_GOOD)?,
            app_extra: signed(value(Cell::APP_EXTRA)?),
            country: signed(value(Cell::COUNTRY)?),
            temp_unit: signed(value(Cell::TEMP_UNIT)?),
            cola,
            hw_version: signed(value(Cell::HW_VERSION)?),
            i2c_errors: value(Cell::I2C_ERRORS)?,
            use_time_s: value(Cell::USE_TIME)?,
            purify_volume: value(Cell::PURIFY_VOLUME)?,
            aqi_sum: value(Cell::AQI_SUM)?,
            aqi_samples: value(Cell::AQI_SAMPLES)?,
        })
    }

    /// The settings the original would start with. A value it would not have written leaves
    /// the default.
    pub(super) fn restore_settings(&mut self, stock: &Stock) {
        let value = |cell| self.words.value(cell);
        let flag = |cell| match value(cell) {
            Some(word @ 0..=1) => Some(word == 1),
            _ => None,
        };
        let (mode, level) = match value(Cell::MODE) {
            Some(0) => (Some(Mode::Auto), None),
            Some(1) => (Some(Mode::Sleep), None),
            Some(6) => (Some(Mode::Favorite), None),
            Some(5) => (Some(Mode::Manual), Some(1)),
            Some(4) => (Some(Mode::Manual), Some(2)),
            Some(2) => (Some(Mode::Manual), Some(3)),
            _ => (None, None),
        };
        let brightness = value(Cell::LED_LEVEL)
            .and_then(|v| u8::try_from(v).ok())
            .and_then(|v| BRIGHTNESS_MAX.checked_sub(v));
        let requests = [
            mode.map(Request::SetMode),
            level.map(Request::SetFanLevel),
            brightness.map(Request::SetBrightness),
            flag(Cell::CHILD_LOCK).map(Request::SetChildLock),
            flag(Cell::BEEP).map(Request::SetBuzzer),
            flag(Cell::RUN_STATE).map(Request::SetPower),
            stock::favorite_index(stock.favorite_rpm()).map(Request::SetFavoriteLevel),
        ];
        self.requests(requests.into_iter().flatten());
    }

    /// Speeds from the memory: Sleep, the manual levels and the steps of Auto come from the
    /// level speeds, Favorite has its own. A speed outside the original's range, or a table
    /// that is not in order, leaves the current one.
    pub(super) fn apply_speeds(&mut self, stock: &Stock) {
        let Some(motor) = self.motor else {
            return;
        };
        let hz = |rpm: u32| -> u16 {
            u16::try_from(rpm / u32::from(board::RPM_PER_HZ))
                .unwrap_or(u16::MAX)
                .clamp(motor.min_run_hz(), motor.max_hz())
        };
        let in_range =
            |rpm: u32| i32::try_from(rpm).is_ok_and(|rpm| stock::SPEED_RPM.contains(&rpm));
        let favorite = stock.favorite_rpm();
        self.ctl
            .set_favorite_hz(in_range(favorite).then(|| hz(favorite)));
        let level = stock.level_speeds();
        if !level.into_iter().all(in_range) {
            return;
        }
        let mut raw = board::speed_table();
        raw.sleep_hz = hz(level[0]);
        raw.auto_no_reading_hz = raw.sleep_hz;
        raw.manual_hz = [hz(level[1]), hz(level[3]), hz(level[4])];
        // A limit the original would not take leaves its default, not a table without order.
        let good = i32::try_from(stock.aqi_good).unwrap_or(i32::MAX);
        let bands = if Stock::aqi_good_ok(good) {
            stock.bands()
        } else {
            stock::STOCK_BANDS
        };
        for (step, rpm) in raw.auto_steps.iter_mut().zip(level) {
            step.hz = hz(rpm);
        }
        for (step, limit) in raw.auto_steps.iter_mut().skip(1).zip(bands) {
            step.pm25_at_least = limit.saturating_add(1);
        }
        if let Some(table) = SpeedTable::new(raw, motor) {
            self.ctl.set_table(Some(table));
        }
    }

    /// Store what changed, as the original's setters do, and apply what the host wrote. A
    /// value that was only read is not written again.
    pub(super) fn persist(&mut self) {
        let settings = self.ctl.settings();
        let mut changed = self.link.take_stock_changed();
        if let Some(used) = self.link.take_filter_use() {
            self.set_use(used);
        }
        let words = &mut self.words;
        let Some(stock) = self.link.stock_mut() else {
            return;
        };
        if settings.favorite_level != self.favorite_seen {
            // A level chosen elsewhere moves the stored speed to that level's.
            self.favorite_seen = settings.favorite_level;
            if let Some(&rpm) = stock::FAVORITE_RPM.get(usize::from(settings.favorite_level)) {
                changed |= stock.speeds[stock::SPEED_FAVORITE] != rpm;
                stock.speeds[stock::SPEED_FAVORITE] = rpm;
            }
        }
        // The statistics are counted in the memory's words.
        for (field, cell) in [
            (&mut stock.use_time_s, Cell::USE_TIME),
            (&mut stock.purify_volume, Cell::PURIFY_VOLUME),
            (&mut stock.aqi_sum, Cell::AQI_SUM),
            (&mut stock.aqi_samples, Cell::AQI_SAMPLES),
            (&mut stock.i2c_errors, Cell::I2C_ERRORS),
        ] {
            if let Some(v) = words.value(cell) {
                *field = v;
            }
        }
        let stock = *stock;
        if let Some(before) = self.persisted.replace(settings) {
            let entry = |s: Settings| {
                [
                    (Cell::MODE, mode_word(s)),
                    (Cell::LED_LEVEL, inverted(s.brightness)),
                    (Cell::RUN_STATE, s.power.into()),
                    (Cell::CHILD_LOCK, s.child_lock.into()),
                    (Cell::BEEP, s.buzzer.into()),
                ]
            };
            for ((_, old), (cell, new)) in entry(before).into_iter().zip(entry(settings)) {
                if old != new {
                    words.want(cell, new);
                }
            }
        }
        if !changed {
            return;
        }
        for (i, rpm) in stock.level_speeds().into_iter().enumerate() {
            words.want(Cell::level_speed(i), rpm);
        }
        for (cell, value) in [
            (Cell::FAVORITE_SPEED, stock.favorite_rpm()),
            (Cell::FILTER_MAX, stock.filter_max_h),
            (Cell::AQI_GOOD, stock.aqi_good),
            (Cell::APP_EXTRA, stock.app_extra.cast_unsigned()),
            (Cell::COUNTRY, stock.country.cast_unsigned()),
            (Cell::TEMP_UNIT, stock.temp_unit.cast_unsigned()),
        ] {
            words.want(cell, value);
        }
        for (i, bytes) in stock.cola.as_chunks::<4>().0.iter().enumerate() {
            words.want(Cell::cola(i), u32::from_le_bytes(*bytes));
        }
        if let Some(filter) = &mut self.filter {
            filter.set_max_hours(stock.filter_max_h);
        }
        self.apply_speeds(&stock);
    }
}
