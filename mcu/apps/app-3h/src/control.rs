//! Controller, PM freshness and the host link in thread mode.
//!
//! The UART speaks MIIO, with our service 91 once the ESP32 read 91:1 (`docs/MIIO_EXTENSIONS.md`).
//! The fan demand below does not treat a silent host as a stop, except the link-loss mutant.
use crate::{DEMAND_HZ, MOTOR_RPM, STANDSTILL, status};
use crate::{button::BUTTON_PRESSES, pm::PM_READING, th::TH_READING};
use core::sync::atomic::Ordering;
use embassy_futures::select::{Either4, select4};
use embassy_time::{Duration, Timer};
use embedded_io_async::{Read, Write};
use purifier_core::Instant;

// Cargo supplies decimal semver components; evaluating these constants fails the build on overflow.
const fn version_component(value: &str) -> u16 {
    let bytes = value.as_bytes();
    let mut index = 0;
    let mut result = 0u16;
    assert!(!bytes.is_empty());
    while index < bytes.len() {
        let digit = bytes[index];
        assert!(digit >= b'0' && digit <= b'9');
        result = match result.checked_mul(10) {
            Some(n) => n,
            None => panic!("version component overflow"),
        };
        result = match result.checked_add((digit - b'0') as u16) {
            Some(n) => n,
            None => panic!("version component overflow"),
        };
        index += 1;
    }
    result
}
const FW_VERSION: link_service::FwVersion = link_service::FwVersion {
    major: version_component(env!("CARGO_PKG_VERSION_MAJOR")),
    minor: version_component(env!("CARGO_PKG_VERSION_MINOR")),
    patch: version_component(env!("CARGO_PKG_VERSION_PATCH")),
    build: 0,
};

#[embassy_executor::task]
pub async fn control_link_task(mut uart: embassy_stm32::usart::BufferedUart<'static>) {
    use link_service::{CurveOutput, Front, Identity, Snapshot, curve_state};
    use purifier_core::{
        Controller, Pm25Mean, Pm25Tracker, SpeedTable, air::Fresh, curve, layer, mean,
    };
    let table = board_3h::speed_table()
        .zip(crate::motor_params())
        .and_then(|(table, motor)| SpeedTable::new(table, motor));
    let mut ctl =
        Controller::new(board_3h::boot_settings(), table).with_curve(curve::anchor_x(None), None);
    let mut curve_layer = layer::Layer::new();
    let mut pm_mean = Pm25Mean::new();
    let mut led_bands =
        purifier_core::indicator::Bands::new(purifier_core::indicator::LED_THRESHOLDS);
    let mut mean_next_ms = embassy_time::Instant::now()
        .as_millis()
        .saturating_add(mean::TICK_MS);
    // No demand until the EEPROM read-out is settled: the start-up settings are a placeholder
    // (power on), and a stored Off must not run the motor in between.
    DEMAND_HZ.store(0, Ordering::Relaxed);
    let now_ms = embassy_time::Instant::now().as_millis();
    // 91:4 lets the ESP32 check an image it sent through the stock bootloader.
    let mut link = Front::new(
        Identity {
            // 91:5 names the image the ESP32 sent: the version it was signed with, when it was.
            fw: board_3h::update_entry::running_version().map_or(
                FW_VERSION,
                |(major, minor, patch, build)| link_service::FwVersion {
                    major,
                    minor,
                    patch,
                    build,
                },
            ),
            image: board_3h::update_entry::running_slot(),
            uid: Some(board_3h::update_entry::unique_id()),
        },
        now_ms,
    );
    link.set_reboot_cause(crate::RESET_CAUSE.load(Ordering::Relaxed));
    // MIIO 10:8: a motor speed set directly, until the next power or mode intent.
    let mut motor_override: Option<(u16, u16)> = None;
    let mut nv_handed_over = false;
    // Favorite level at the previous pass: a change from elsewhere (MIIO, panel) moves the
    // stock favorite speed to that level's speed, as MIIO 10:10 does.
    let mut favorite_seen = ctl.settings().favorite_level;
    // Settings as last written (or as restored): only a change is written, as v17's setters do.
    let mut persisted: Option<purifier_core::Settings> = None;
    let mut tracker = Pm25Tracker::new(board_3h::PM_STALE_MS);
    let mut last = None;
    let mut th_tracker = Fresh::<(i16, u16)>::new(board_3h::TH_STALE_MS);
    let mut th_last = None;
    let mut input = [0u8; 128];
    let mut output = [0u8; link_service::LINE_OUT];
    let mut read_errors = 0u32;
    let mut was_powered = ctl.settings().power;
    let mut door_was_open = false;
    loop {
        let now = Instant::from_millis(embassy_time::Instant::now().as_millis());
        let stale = tracker.next_change(now).map(|t| t.as_millis());
        let th_stale = th_tracker.next_change(now).map(|t| t.as_millis());
        let stale = match (stale, th_stale) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let deadline = match stale {
            Some(at) => link.next_deadline_ms().min(at),
            None => link.next_deadline_ms(),
        }
        .min(mean_next_ms);
        let deadline = curve_layer
            .next_tick_ms()
            .map_or(deadline, |at| deadline.min(at));
        let event = select4(
            async { uart.read(&mut input).await },
            select4(
                PM_READING.wait(),
                TH_READING.wait(),
                BUTTON_PRESSES.receive(),
                crate::oled::PANEL_EFFECTS.receive(),
            ),
            // A supervisor level changed: report it now instead of at the next deadline.
            status::changed(),
            Timer::at(embassy_time::Instant::from_millis(deadline)),
        )
        .await;
        let now_ms = embassy_time::Instant::now().as_millis();
        let mut woke_with = None;
        let mut th_woke_with = None;
        let mut button_woke_with = None;
        let mut effect_woke_with = None;
        if !nv_handed_over && !matches!(crate::nv::state(), crate::nv::NvState::Pending) {
            nv_handed_over = true;
            // v17 keeps its settings and speeds in the EEPROM: a recognised image gives
            // them back (`docs/rust-rewrite/MIIO_PARITY.md`).
            if let Some(stock) = load_stock() {
                restore_settings(&mut ctl, &stock);
                apply_speeds(&mut ctl, &stock);
                favorite_seen = ctl.settings().favorite_level;
                link.set_stock(Some(stock));
            }
            // Curve anchors (§3.1): only a recognised image supplies them.
            let (x, y) = curve_anchors(table.is_some());
            ctl = ctl.with_curve(x, y);
            defmt::info!("curve: active={}", ctl.curve_active());
        }
        match event {
            Either4::First(Ok(n)) => {
                link.observe_standstill(now_ms, STANDSTILL.load(Ordering::Relaxed));
                link.on_bytes(now_ms, &input[..n], &mut ctl);
            }
            Either4::First(Err(_)) => {
                read_errors = read_errors.saturating_add(1);
                if read_errors.is_power_of_two() {
                    defmt::warn!("host UART read errors: {}", read_errors);
                }
                Timer::after(Duration::from_millis(10)).await;
            }
            Either4::Second(Either4::First(reading)) => woke_with = Some(reading),
            Either4::Second(Either4::Second(reading)) => th_woke_with = Some(reading),
            Either4::Second(Either4::Third(press)) => button_woke_with = Some(press),
            Either4::Second(Either4::Fourth(effect)) => effect_woke_with = Some(effect),
            Either4::Third(()) | Either4::Fourth(()) => {}
        }
        let hold = link.update_hold();
        if link.take_update_silence() && !cfg!(feature = "mutant-beep-update-keeps-tone") {
            crate::beep::request(crate::beep::BeepRequest::Silence);
        }
        match link.take_commissioning() {
            Some(link_service::Commission::Accepted) => {
                defmt::info!("panel: host opens a commissioning window");
            }
            // No controller slot left, or another window or reset pending (MIIO_EXTENSIONS.md §6).
            Some(link_service::Commission::Refused) => {
                crate::oled::note(ui_3h::Note::NoControllerSlot);
            }
            Some(link_service::Commission::Unanswered) => {
                defmt::warn!("panel: commissioning request not answered");
            }
            None => {}
        }
        // Take a pending reading on every pass, whichever source woke the task: the select polls the
        // link first, so sustained link traffic must not be able to starve the sensor input.
        if let Some((at_ms, value)) = woke_with.or_else(|| PM_READING.try_take()) {
            tracker.update(Instant::from_millis(at_ms), value);
            pm_mean.reading(at_ms, value);
            last = Some(value);
        }
        if let Some((at_ms, value)) = th_woke_with.or_else(|| TH_READING.try_take()) {
            let value = (value.temp_decic, value.rh_permille);
            th_tracker.update(Instant::from_millis(at_ms), value);
            th_last = Some(value);
        }
        let th = if cfg!(feature = "mutant-th-stale-ignored") {
            th_last
        } else {
            th_tracker.current(Instant::from_millis(now_ms))
        };
        let pm = if cfg!(feature = "mutant-pm-stale-ignored") {
            last
        } else {
            tracker.current(Instant::from_millis(now_ms))
        };
        crate::filter::note_pm(pm);
        // One mean entry per second; a long gap starts the schedule again from now.
        if now_ms.saturating_sub(mean_next_ms) > 10 * mean::TICK_MS {
            mean_next_ms = now_ms;
        }
        while now_ms >= mean_next_ms {
            pm_mean.tick(mean_next_ms);
            mean_next_ms = mean_next_ms.saturating_add(mean::TICK_MS);
        }
        let supervisor = status::take();
        let legacy_hz = ctl.demand_hz(pm);
        let set = ctl.current_set();
        let pm25_avg_x10 = pm_mean.mean_x10(now_ms);
        let step = curve_layer.step(&layer::Inputs {
            now_ms,
            // Row 1, including a condition that came and went since the previous pass.
            inhibit: supervisor.now.latched
                || supervisor.now.door_open
                || supervisor.now.stall_backoff
                || supervisor.seen.latched
                || supervisor.seen.door_open
                || supervisor.seen.stall_backoff,
            off: ctl.take_power_dip(),
            update_hold: link.update_hold(),
            set,
            params: set.map_or(curve::CurveParams::AUTO_DEFAULT, |s| ctl.curve(s).params),
            active: ctl.anchor_y().map(|y| layer::Active {
                x: ctl.anchor_x(),
                y,
                auto_no_reading_hz: ctl.auto_no_reading_hz().unwrap_or(0),
            }),
            mean_x10: pm25_avg_x10,
            legacy_hz,
        });
        if let Some(rpm) = link.take_motor_set() {
            motor_override = crate::motor_params().map(|motor| {
                let hz = u16::try_from(rpm / u32::from(board_3h::RPM_PER_HZ)).unwrap_or(u16::MAX);
                (hz.clamp(motor.min_run_hz(), motor.max_hz()), ctl.mode_gen())
            });
        }
        if motor_override.is_some_and(|(_, generation)| generation != ctl.mode_gen()) {
            motor_override = None;
        }
        let hz = if !nv_handed_over && !cfg!(feature = "mutant-nv-demand-early") {
            // The read-out is still pending: what the settings will be is not known yet.
            0
        } else if cfg!(feature = "mutant-link-loss-stops-fan") && !link.extended() {
            0
        } else if let Some((hz, _)) = motor_override.filter(|_| step.demand_hz > 0) {
            hz
        } else {
            step.demand_hz
        };
        DEMAND_HZ.store(hz, Ordering::Relaxed);
        let curve_out = CurveOutput {
            pm25_avg_x10,
            curve_target: step.curve_target,
            ramp_cmd: step.ramp_cmd,
        };
        let motor = match MOTOR_RPM.load(Ordering::Relaxed) {
            0 => None,
            word => Some(link_service::Motor {
                rpm: u16::try_from(word & 0xFFFF).unwrap_or(u16::MAX),
                // The applied clock in the stock speed scale (setpoints are four times the Hz).
                target_rpm: crate::APPLIED_HZ
                    .load(Ordering::Relaxed)
                    .saturating_mul(board_3h::RPM_PER_HZ),
            }),
        };
        {
            use purifier_core::indicator;
            let settings = ctl.settings();
            let led = if ctl.curve_active() {
                led_bands.update(indicator::indicator_input(&pm_mean, now_ms))
            } else {
                let [_, b1, b2, b3, b4, b5] = ctl.anchor_x();
                pm.map(|v| indicator::led(indicator::band(v, [b1, b2, b3, b4, b5])))
            };
            let duty = if settings.power {
                indicator::duty_percent(settings.brightness)
            } else {
                0
            };
            // A boot step of an update went backwards: red for the rest of that session,
            // whatever the power and brightness (MIIO `updating <percent>`).
            let (led, duty) = if link.update_progress().red() {
                (Some(indicator::RED), indicator::duty_percent(2))
            } else {
                (led, duty)
            };
            crate::aqi_led::show(led, duty);
        }
        let mut snap = Snapshot {
            filter: crate::filter::life(),
            temp: th.map(|v| v.0),
            rh: th.map(|v| v.1),
            th_fault: th_tracker.silent(Instant::from_millis(now_ms)),
            nvm_fault: crate::nv::fault(),
            standstill: STANDSTILL.load(Ordering::Relaxed),
            door_open: supervisor.now.door_open,
            stall_backoff: supervisor.now.stall_backoff,
            latched: supervisor.now.latched,
            pm25: pm,
            pm_fault: tracker.silent(Instant::from_millis(now_ms)),
            curve: None,
            motor,
            filter_tag: crate::rfid::latest().map(|tag| link_service::FilterTag {
                uid: tag.uid,
                pages: tag.pages,
            }),
            // Only with a fresh PM2.5: the other values come from the same frames.
            particles: if pm.is_some() {
                crate::pm::particles()
            } else {
                link_service::Particles {
                    serial: crate::pm::particles().serial,
                    ..link_service::Particles::default()
                }
            },
        };
        // The gestures run in the panel task; the host is not told about presses.
        while let Some((_, _key, _press)) = button_woke_with
            .take()
            .or_else(|| BUTTON_PRESSES.try_receive().ok())
        {
            #[cfg(feature = "sim")]
            note_key(_key, _press);
        }
        while let Some(effect) = effect_woke_with
            .take()
            .or_else(|| crate::oled::PANEL_EFFECTS.try_receive().ok())
        {
            // The panel ignores keys during an update; an effect queued before it is dropped.
            if !hold {
                apply_panel(effect, &mut ctl, &mut link);
            }
        }
        if let Some(request) = link.take_qr() {
            crate::oled::qr(request);
        }
        if let Some(seconds) = link.take_identify() {
            // A request to be found beeps even with the buzzer off; not during an update.
            if seconds > 0 && !hold {
                crate::beep::request(crate::beep::BeepRequest::Chirp);
            }
            crate::oled::identify(seconds);
        }
        persist(&mut ctl, &mut link, &mut favorite_seen, &mut persisted);
        let settings = ctl.settings();
        if settings.power && !was_powered {
            // Stock shows the filter life when the purifier is switched on.
            if let Some(life) = snap.filter {
                crate::oled::note(ui_3h::Note::FilterLife(life.life_pct));
            }
        }
        was_powered = settings.power;
        if snap.door_open != door_was_open {
            crate::oled::local_input();
            if !snap.door_open {
                // A filter may have been changed: read its tag again.
                crate::rfid::request_read();
            }
            door_was_open = snap.door_open;
        }
        // MIIO 15:12, kept in the EEPROM: 1 shows Fahrenheit.
        let temp_unit = if link.stock().is_some_and(|s| s.temp_unit == 1) {
            ui_3h::screens::TempUnit::Fahrenheit
        } else {
            ui_3h::screens::TempUnit::Celsius
        };
        crate::oled::publish(ui_status(
            settings,
            &snap,
            link.net_ui(),
            hold,
            link.update_progress().shown(),
            link.extended(),
            temp_unit,
        ));
        // After the panel: the record carries the settings that go out with this pass.
        snap.curve = Some(curve_state(&ctl, curve_out));
        if link.host_acknowledged() {
            crate::healthy::note_host_answer();
        }
        while let Some(frame) = link.poll_tx(
            embassy_time::Instant::now().as_millis(),
            ctl.settings(),
            snap,
            &mut output,
        ) {
            if uart.write_all(frame).await.is_err() {
                Timer::after(Duration::from_millis(10)).await;
                break;
            }
        }
        if link.handover_due(embassy_time::Instant::now().as_millis()) {
            let _ = uart.flush().await;
            Timer::after(Duration::from_millis(5)).await;
            // The awaits above took time: decide on a fresh reading. A fan that started
            // turning again cancels the hand-over (the host learns it from the Status).
            let now_ms = embassy_time::Instant::now().as_millis();
            link.observe_standstill(now_ms, STANDSTILL.load(Ordering::Relaxed));
            if link.handover_due(now_ms) {
                // No flush of the log here: a blocked log transport must not be able to
                // hold an accepted hand-over.
                defmt::info!("update: entering the stock update window");
                board_3h::update_entry::enter();
            }
        }
    }
}

/// Simulation only: the presses that reached this task, per key (0 touch, 1 rear button), short at
/// `2 * key` and long at `2 * key + 1`. The Renode suites read it by its symbol.
#[cfg(feature = "sim")]
#[unsafe(no_mangle)]
pub static SIM_KEY_EVENTS: [core::sync::atomic::AtomicU32; 4] =
    [const { core::sync::atomic::AtomicU32::new(0) }; 4];

#[cfg(feature = "sim")]
fn note_key(key: u8, press: purifier_core::button::Press) {
    let long = usize::from(matches!(press, purifier_core::button::Press::Long));
    if let Some(count) = SIM_KEY_EVENTS.get(usize::from(key) * 2 + long) {
        count.fetch_add(1, Ordering::Relaxed);
    }
}

/// The stock values of a recognised EEPROM image.
fn load_stock() -> Option<link_service::Stock> {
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
fn restore_settings(ctl: &mut purifier_core::Controller, stock: &link_service::Stock) {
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
fn apply_speeds(ctl: &mut purifier_core::Controller, stock: &link_service::Stock) {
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
fn curve_anchors(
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
fn persist(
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

fn apply_requests(
    ctl: &mut purifier_core::Controller,
    requests: impl Iterator<Item = purifier_core::Request>,
) {
    for request in requests {
        if ctl.apply(request).is_err() {
            defmt::warn!("panel: request out of range");
        }
    }
}

/// Apply one panel gesture (`ui_3h::input`). The settings a factory reset restores and a filter
/// reset reach the EEPROM through `nv.rs` like any other change.
fn apply_panel(
    effect: ui_3h::input::Effect,
    ctl: &mut purifier_core::Controller,
    link: &mut link_service::Front,
) {
    use purifier_core::{Request, panel};
    use ui_3h::input::Effect;
    let chirp = ctl.settings().buzzer || cfg!(feature = "mutant-beep-ignores-setting");
    match effect {
        Effect::Chirp | Effect::Beep => {
            if chirp {
                crate::beep::request(crate::beep::BeepRequest::Chirp);
            }
        }
        Effect::NextMode => apply_requests(ctl, panel::next_mode(ctl.settings()).requests()),
        Effect::LockedTouch => link.child_lock_trigger(),
        Effect::NextBrightness => {
            apply_requests(ctl, panel::next_brightness(ctl.settings()).requests());
        }
        Effect::SetPower(on) => apply_requests(ctl, [Request::SetPower(on)].into_iter()),
        Effect::SetSound(on) => apply_requests(ctl, [Request::SetBuzzer(on)].into_iter()),
        Effect::MatterCode | Effect::Pairing { .. } => {
            if matches!(effect, Effect::Pairing { unlock: true }) {
                apply_requests(ctl, [Request::SetChildLock(false)].into_iter());
            }
            if !link.request_commissioning() {
                defmt::warn!("panel: pairing request not sent (host without the extension)");
            }
        }
        Effect::NetworkReset { unlock } => {
            if unlock {
                apply_requests(ctl, [Request::SetChildLock(false)].into_iter());
            }
            link.request_restore();
        }
        Effect::FactoryReset => {
            let d = board_3h::boot_settings();
            apply_requests(
                ctl,
                [
                    Request::SetChildLock(d.child_lock),
                    Request::SetMode(d.mode),
                    Request::SetFanLevel(d.fan_level),
                    Request::SetFavoriteLevel(d.favorite_level),
                    Request::SetBuzzer(d.buzzer),
                    Request::SetBrightness(d.brightness),
                    Request::SetPower(d.power),
                ]
                .into_iter(),
            );
            link.request_restore();
            // The settings above are written to the EEPROM as any change is.
            defmt::info!("panel: factory reset");
        }
        Effect::ResetFilter => {
            crate::filter::reset();
        }
        Effect::RestartFan => crate::request_fault_clear(),
    }
}

/// What the screen shows, from the settings, the sensors and the link.
fn ui_status(
    settings: purifier_core::Settings,
    snap: &link_service::Snapshot,
    net: ui_3h::NetUi,
    updating: bool,
    update_shown: Option<u8>,
    extended: bool,
    temp_unit: ui_3h::screens::TempUnit,
) -> ui_3h::Status {
    use ui_3h::screens::{BrightnessView, ModeView};
    let mode = match settings.mode {
        purifier_core::Mode::Auto => ModeView::Auto,
        purifier_core::Mode::Sleep => ModeView::Sleep,
        purifier_core::Mode::Favorite => ModeView::Favorite(settings.favorite_level),
        purifier_core::Mode::Manual => ModeView::Level(settings.fan_level),
    };
    let brightness = match settings.brightness {
        0 => BrightnessView::Off,
        1 => BrightnessView::Dim,
        _ => BrightnessView::Bright,
    };
    ui_3h::Status {
        powered: settings.power,
        mode,
        pm25: snap.pm25,
        // Tenths of °C to whole degrees of the chosen unit.
        temp: snap.temp.map(|t| temp_unit.from_tenths_c(t)),
        temp_unit,
        rh: snap.rh.map(|r| {
            u8::try_from(r.saturating_add(5) / 10)
                .unwrap_or(100)
                .min(100)
        }),
        net,
        child_lock: settings.child_lock,
        door_open: snap.door_open,
        // The stock firmware numbers the stopped-fan fault 1.
        fault: snap.latched.then_some(1),
        // The MCU's own update has no percentage; the ESP32's shows the highest reached.
        update: if updating {
            Some(None)
        } else if net == ui_3h::NetUi::Updating {
            Some(update_shown)
        } else {
            None
        },
        brightness,
        sound: settings.buzzer,
        matter: extended,
    }
}
