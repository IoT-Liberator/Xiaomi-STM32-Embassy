//! Controller, PM freshness and the host link in thread mode.
//!
//! During the initial read, storage/settings.rs preserves live commands.
//! storage/eeprom.rs delegates readback to crates/purifier-storage/src/sync.rs.
//! The UART speaks MIIO, with our service 91 once the ESP32 read 91:1 (`docs/MIIO_EXTENSIONS.md`).
//! The fan demand below does not treat a silent host as a stop.
//! See `../motor.rs` for the path from `DEMAND_RPM` to the timer. For the
//! installed version see `mcu/crates/link-service/src/version.rs`. After replies,
//! `runtime/update.rs` checks standstill before the 3H loader takes over.
use crate::motor::{DEMAND_RPM, MOTOR_RPM, STANDSTILL};
use crate::sensors::{climate::TH_READING, particles::PM_READING};
use crate::status;
use core::sync::atomic::Ordering;
use embassy_futures::select::{Either3, Either4};
use purifier_runtime::{Cycle, Effects, Inputs};

use crate::storage::settings::{apply_speeds, load_eeprom_values, restore_settings, stage_changes};
use embassy_time::{Duration, Timer};
use embedded_io_async::{Read, Write};
use purifier_core::Instant;

#[embassy_executor::task]
pub async fn control_link_task(uart: embassy_stm32::usart::BufferedUart<'static>, cause: u8) {
    run(uart, cause).await
}

/// Publish this cycle's air sample and requested speed together in thread mode.
/// The interrupt consumes only DEMAND_RPM. MotorPort::apply enforces the interlocks.
fn update_demand(
    cycle: &mut Cycle,
    inputs: Inputs,
    ctl: &mut purifier_core::Controller,
    link: &mut link_service::HostLink,
) -> Effects {
    let effects = cycle.step(inputs, None, ctl, link);
    crate::storage::filter::note_pm(effects.air.pm25);
    DEMAND_RPM.store(
        effects.rpm.map_or(0, purifier_core::profile::Rpm::get),
        Ordering::Relaxed,
    );
    effects
}

async fn run(mut uart: impl Read + Write, cause: u8) {
    use link_service::{HostLink, Snapshot, curve_state};
    use purifier_core::{Controller, SpeedTable};
    let table = crate::motor::motor_params()
        .and_then(|motor| SpeedTable::new(purifier_boards::speed_table(), motor));
    // Count input from the start, but never announce ON after a retained contact stop.
    let unsettled = purifier_core::Settings {
        power: !purifier_boards::boot_attempt::power_cancelled(),
        ..purifier_boards::boot_settings()
    };
    let mut ctl = Controller::new(unsettled, table);
    let mut cycle = Cycle::new(
        embassy_time::Instant::now().as_millis(),
        purifier_boards::PM_STALE_MS,
        purifier_boards::TH_STALE_MS,
    );
    // No demand until the EEPROM read-out is settled: a unit that was off must not run the
    // motor in between.
    DEMAND_RPM.store(0, Ordering::Relaxed);
    let now_ms = embassy_time::Instant::now().as_millis();
    let mut link = HostLink::new(crate::runtime::identity(cause), now_ms, crate::MODEL);
    link.set_reboot_cause(cause);
    let mut nv_handed_over = false;
    // Favorite level at the previous pass: a change from elsewhere (MIIO, panel) moves the
    // stock favorite speed to that level's speed, as MIIO 10:10 does.
    let mut favorite_seen = ctl.settings().favorite_level;
    // Compare against the restored settings, then the last values sent to the writer.
    let mut settings_baseline: Option<purifier_core::Settings> = None;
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
            crate::ui::panel::PANEL_EFFECTS.receive(),
            // A supervisor level changed: report it now instead of at the next deadline.
            status::changed(),
            Timer::at(embassy_time::Instant::from_millis(deadline)),
        )
        .await;
        purifier_boards::boot_attempt::note_step(purifier_boards::boot_attempt::step::CONTROL);
        let now_ms = embassy_time::Instant::now().as_millis();
        let mut woke_with = None;
        let mut th_woke_with = None;
        let mut effect_woke_with = None;
        if !nv_handed_over
            && !matches!(
                crate::storage::eeprom::state(),
                crate::storage::eeprom::NvState::Pending
            )
        {
            nv_handed_over = true;
            // The first persistence pass compares against the decoded image,
            // so accepted host and panel commands during the read are saved.
            let (saved, favorite_requested) = restore_settings(&mut ctl);
            settings_baseline = Some(saved);
            if let Some(values) = load_eeprom_values() {
                apply_speeds(&mut ctl, &values);
                // Even a command selecting the boot default can replace
                // a custom RPM that has no favorite index.
                favorite_seen = if favorite_requested {
                    u8::MAX
                } else {
                    saved.favorite_level
                };
                link.set_eeprom_values(Some(values));
            }
        }
        let supervisor = status::take();
        let door_open = supervisor.now.door_open;
        let refusal = crate::motor::door_confirmed_open();
        link.model_state.power_refused = refusal;
        let powered_before_input = ctl.settings().power;
        // A brief opening may already be over when UART input wakes us.
        // Discard the old UID before that input can set filter hours.
        if door_open || supervisor.seen.door_open || door_was_open {
            crate::storage::tag_task::invalidate();
            if !door_open {
                crate::storage::tag_task::request_read();
            }
        }
        if door_open != door_was_open || supervisor.seen.door_open {
            crate::ui::panel::local_input();
            door_was_open = door_open;
        }
        match event {
            Either4::First(Ok(n)) => {
                link.observe_standstill(STANDSTILL.load(Ordering::Relaxed));
                link.observe_filter_tag(door_open, crate::storage::tag_task::latest().is_some());
                link.on_bytes(now_ms, &input[..n], &mut ctl);
            }
            Either4::First(Err(_)) => {
                read_errors = read_errors.saturating_add(1);
                if read_errors.is_power_of_two() {
                    defmt::warn!("host UART read errors: {}", read_errors);
                }
                Timer::after(Duration::from_millis(10)).await;
            }
            Either4::Second(Either3::First(reading)) => woke_with = Some(reading),
            Either4::Second(Either3::Second(reading)) => th_woke_with = Some(reading),
            Either4::Second(Either3::Third(effect)) => effect_woke_with = Some(effect),
            Either4::Third(()) | Either4::Fourth(()) => {}
        }
        let hold = link.update_hold();
        if link.take_update_silence() {
            crate::ui::buzzer::request(crate::ui::buzzer::BeepRequest::Silence);
        }
        match link.take_commissioning() {
            Some(link_service::CommissioningAnswer::Accepted) => {
                defmt::info!("panel: host opens a commissioning window");
            }
            // No controller slot left, or another window or reset pending (MIIO_EXTENSIONS.md §6).
            Some(link_service::CommissioningAnswer::Refused) => {
                crate::ui::panel::note(purifier_ui::Note::NoControllerSlot);
            }
            Some(link_service::CommissioningAnswer::Unanswered) => {
                defmt::warn!("panel: commissioning request not answered");
            }
            None => {}
        }
        // The gestures run in the panel task.
        while let Some(effect) = effect_woke_with
            .take()
            .or_else(|| crate::ui::panel::PANEL_EFFECTS.try_receive().ok())
        {
            // The panel ignores keys during an update; an effect queued before it is dropped.
            if !hold {
                apply_panel(effect, &mut ctl, &mut link);
            }
        }
        // A toggle action or delayed key must not bypass a refused power SET.
        if crate::motor::take_contact_stop()
            || (refusal && !powered_before_input && ctl.settings().power)
        {
            let _ = ctl.apply(purifier_core::Request::SetPower(false));
        }
        stage_changes(
            &mut ctl,
            &mut link,
            &mut favorite_seen,
            &mut settings_baseline,
        );
        // Take a pending reading on every pass, whichever source woke the task: the select polls the
        // link first, so sustained link traffic must not be able to starve the sensor input.
        let pm = woke_with.or_else(|| PM_READING.try_take());
        let climate = th_woke_with
            .or_else(|| TH_READING.try_take())
            .map(|(at, v)| (at, (v.temp_decic, v.rh_permille)));
        let Effects {
            air,
            th,
            pm_fault,
            th_fault,
            curve_out,
            led,
            duty,
            ..
        } = update_demand(
            &mut cycle,
            Inputs {
                now_ms,
                nv_handed_over,
                supervisor,
                pm,
                pm_held: false,
                climate,
            },
            &mut ctl,
            &mut link,
        );
        let pm = air.pm25;
        let motor = match MOTOR_RPM.load(Ordering::Relaxed) {
            0 => None,
            word => Some(link_service::MotorSpeeds {
                rpm: u16::try_from(word & 0xFFFF).unwrap_or(u16::MAX),
                // The applied clock in the stock speed scale (setpoints are four times the Hz).
                target_rpm: crate::motor::APPLIED_HZ
                    .load(Ordering::Relaxed)
                    .saturating_mul(purifier_boards::RPM_PER_HZ),
            }),
        };
        crate::ui::indicators::show(led, duty);
        let mut snap = Snapshot {
            filter: crate::storage::filter::life(),
            temp: th.map(|v| v.0),
            rh: th.map(|v| v.1),
            th_fault,
            nvm_fault: crate::storage::eeprom::fault(),
            door_open: supervisor.now.door_open,
            stall_backoff: supervisor.now.stall_backoff,
            latched: supervisor.now.latched,
            pm25: pm,
            pm_fault,
            curve: None,
            motor,
            filter_tag: crate::storage::tag_task::observed().map(|tag| link_service::FilterTag {
                uid: tag.uid,
                pages: tag.pages,
            }),
            // Only with a fresh PM2.5: the other values come from the same frames.
            particles: if pm.is_some() {
                crate::sensors::particles::particles()
            } else {
                crate::sensors::particles::particles().stale()
            },
        };
        let settings = ctl.settings();
        publish_panel(&mut link, settings, &snap, &mut was_powered, now_ms, hold);
        // After the panel: the record carries the settings that go out with this pass.
        snap.curve = Some(curve_state(&ctl, curve_out));
        if link.host_acknowledged() {
            crate::health::note_host_answer();
        }
        send_replies(&mut uart, &mut link, settings, snap, &mut output).await;
        crate::runtime::update::slot_loader(&mut link, &mut uart).await;
    }
}

/// Keep presentation side effects out of the decision that sets motor demand.
fn publish_panel(
    link: &mut link_service::HostLink,
    settings: purifier_core::Settings,
    snap: &link_service::Snapshot,
    was_powered: &mut bool,
    now_ms: u64,
    hold: bool,
) {
    if let Some(request) = link.take_qr() {
        crate::ui::panel::qr(request);
    }
    if let Some(seconds) = link.take_identify() {
        // A request to be found beeps even with the buzzer off; not during an update.
        if seconds > 0 && !hold {
            crate::ui::buzzer::request(crate::ui::buzzer::BeepRequest::Chirp);
        }
        crate::ui::panel::identify(seconds);
    }
    if settings.power && !*was_powered {
        // Stock shows the filter life when the purifier is switched on.
        if let Some(life) = snap.filter {
            crate::ui::panel::note(purifier_ui::Note::FilterLife(life.life_pct));
        }
    }
    *was_powered = settings.power;
    // MIIO 15:12, kept in the EEPROM: 1 shows Fahrenheit.
    let temp_unit = if link.eeprom_values().is_some_and(|s| s.temp_unit == 1) {
        purifier_ui::screens::TempUnit::Fahrenheit
    } else {
        purifier_ui::screens::TempUnit::Celsius
    };
    let mut shown = purifier_ui::panel::live_status(settings, snap, link, temp_unit);
    shown.original = link.is_original_host(now_ms);
    crate::ui::panel::publish(shown);
}

/// Give each frame its own deadline so a stalled host cannot prevent handover.
async fn send_replies(
    uart: &mut impl Write,
    link: &mut link_service::HostLink,
    settings: purifier_core::Settings,
    snap: link_service::Snapshot,
    output: &mut [u8; link_service::LINE_OUT],
) {
    while let Some(frame) = link.poll_tx(
        embassy_time::Instant::now().as_millis(),
        settings,
        snap,
        output,
    ) {
        purifier_boards::boot_attempt::note_step(purifier_boards::boot_attempt::step::HOST);
        if !matches!(
            embassy_time::with_timeout(Duration::from_millis(60), uart.write_all(frame)).await,
            Ok(Ok(()))
        ) {
            Timer::after(Duration::from_millis(10)).await;
            break;
        }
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

/// Apply one panel gesture (`purifier_ui::keys`). The settings a factory reset restores and a filter
/// reset reach the EEPROM through `storage/eeprom.rs` like any other change.
fn apply_panel(
    effect: purifier_ui::keys::Effect,
    ctl: &mut purifier_core::Controller,
    link: &mut link_service::HostLink,
) {
    use purifier_core::{Request, panel};
    use purifier_ui::keys::Effect;
    let chirp = ctl.settings().buzzer;
    match effect {
        Effect::Chirp | Effect::Beep => {
            if chirp {
                crate::ui::buzzer::request(crate::ui::buzzer::BeepRequest::Chirp);
            }
        }
        Effect::NextMode => apply_requests(ctl, panel::next_mode_for(ctl).requests()),
        Effect::LockedTouch => link.report_locked_touch(),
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
            // Our ESP32 takes it for a factory reset, and it may not have asked for 91:1 yet.
            if link.is_original_host(embassy_time::Instant::now().as_millis()) {
                link.request_restore();
            } else {
                defmt::warn!("panel: network reset not sent (host not known yet)");
            }
        }
        Effect::Unlock => apply_requests(ctl, [Request::SetChildLock(false)].into_iter()),
        Effect::FactoryReset => {
            let d = purifier_boards::boot_settings();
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
            crate::storage::filter::reset();
        }
        Effect::RestartFan => crate::motor::request_fault_clear(),
    }
}
