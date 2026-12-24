//! Controller, PM freshness and the host link in thread mode.
//!
//! The UART speaks MIIO, with our service 91 once the ESP32 read 91:1 (`docs/MIIO_EXTENSIONS.md`).
//! The fan demand below does not treat a silent host as a stop, except the link-loss mutant.
use crate::{DEMAND_HZ, MOTOR_RPM, STANDSTILL, status};
use crate::{button::BUTTON_PRESSES, pm::PM_READING, th::TH_READING};
use core::sync::atomic::Ordering;
use embassy_futures::select::Either4;
use purifier_runtime::{Cycle, Effects, Inputs};
mod mb3;
use embassy_time::{Duration, Timer};
use embedded_io_async::{Read, Write};
use mb3::{apply_speeds, curve_anchors, load_stock, persist, restore_settings};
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
pub async fn control_link_task(uart: embassy_stm32::usart::BufferedUart<'static>) {
    run(uart).await
}

async fn run(mut uart: impl Read + Write) {
    use link_service::{Front, Identity, Snapshot, curve_state};
    use purifier_core::{Controller, SpeedTable, curve};
    let table = board_3h::speed_table()
        .zip(crate::motor_params())
        .and_then(|(table, motor)| SpeedTable::new(table, motor));
    let mut ctl =
        Controller::new(board_3h::boot_settings(), table).with_curve(curve::anchor_x(None), None);
    let mut cycle = Cycle::new(
        embassy_time::Instant::now().as_millis(),
        crate::motor_params(),
        core::num::NonZeroU16::new(board_3h::RPM_PER_HZ).unwrap(),
        board_3h::PM_STALE_MS,
        board_3h::TH_STALE_MS,
    );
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
            // The cause alone: it comes with `set_reboot_cause`.
            last_stop: None,
        },
        now_ms,
    );
    link.set_reboot_cause(crate::RESET_CAUSE.load(Ordering::Relaxed));
    let mut nv_handed_over = false;
    // Favorite level at the previous pass: a change from elsewhere (MIIO, panel) moves the
    // stock favorite speed to that level's speed, as MIIO 10:10 does.
    let mut favorite_seen = ctl.settings().favorite_level;
    // Settings as last written (or as restored): only a change is written, as v17's setters do.
    let mut persisted: Option<purifier_core::Settings> = None;
    let mut input = [0u8; 128];
    let mut output = [0u8; link_service::LINE_OUT];
    let mut read_errors = 0u32;
    let mut was_powered = ctl.settings().power;
    let mut door_was_open = false;
    loop {
        let now = Instant::from_millis(embassy_time::Instant::now().as_millis());
        let deadline = cycle.deadline(now, link.next_deadline_ms());
        let event = purifier_runtime::wait(
            uart.read(&mut input),
            PM_READING.wait(),
            TH_READING.wait(),
            BUTTON_PRESSES.receive(),
            crate::oled::PANEL_EFFECTS.receive(),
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
            // them back (`docs/MIIO_PARITY.md`).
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
        let pm = woke_with.or_else(|| PM_READING.try_take());
        let climate = th_woke_with
            .or_else(|| TH_READING.try_take())
            .map(|(at, v)| (at, (v.temp_decic, v.rh_permille)));
        let supervisor = status::take();
        let Effects {
            hz,
            pm,
            th,
            pm_fault,
            th_fault,
            curve_out,
            led,
            duty,
        } = cycle.step(
            Inputs {
                now_ms,
                nv_handed_over,
                supervisor,
                pm,
                climate,
            },
            &mut ctl,
            &mut link,
        );
        crate::filter::note_pm(pm);
        DEMAND_HZ.store(hz, Ordering::Relaxed);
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
        crate::aqi_led::show(led, duty);
        let mut snap = Snapshot {
            filter: crate::filter::life(),
            temp: th.map(|v| v.0),
            rh: th.map(|v| v.1),
            th_fault,
            nvm_fault: crate::nv::fault(),
            standstill: STANDSTILL.load(Ordering::Relaxed),
            door_open: supervisor.now.door_open,
            stall_backoff: supervisor.now.stall_backoff,
            latched: supervisor.now.latched,
            pm25: pm,
            pm_fault,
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
            network_icon(link.network()),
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
/// `2 * key` and long at `2 * key + 1`. The simulation scenarios read it by its symbol.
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
        Effect::NextMode => apply_requests(ctl, panel::next_mode_for(ctl).requests()),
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
        cover_open: false,
        functions: ui_3h::screens::Functions::default(),
        second: None,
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

fn network_icon(state: Option<link_service::NetState>) -> ui_3h::NetUi {
    use ui_3h::NetUi;
    match state {
        None => NetUi::Unknown,
        Some(link_service::NetState::Unprov) => NetUi::Unprovisioned,
        Some(link_service::NetState::Uap) => NetUi::Commissioning,
        Some(link_service::NetState::Offline) => NetUi::Connecting,
        Some(link_service::NetState::Local) => NetUi::Local,
        Some(link_service::NetState::Cloud) => NetUi::Online,
        Some(link_service::NetState::Updating) => NetUi::Updating,
        // `stop`: the ESP32 turned its network off.
        Some(link_service::NetState::Stop) => NetUi::Unknown,
    }
}
