//! One Embassy control task for every OLED purifier. It awaits UART, sensor,
//! panel and supervisor events, consumes a coherent snapshot and sends replies.
//! ports.rs starts the independent sensor, key, storage, display and motor tasks.
//! This loop orders their messages against UART input. It never waits for a
//! motor pass. The motor executor in ../motor.rs enforces the interlocks.
//! During the 3H EEPROM read, Controller::apply records the fields requested.
//! storage/settings/full_image.rs restores only the others via
//! Controller::restore_untouched in crates/purifier-core/src/controller.rs.
//! storage/settings/prefix.rs restores the other boards before joining this loop.
//! The installed version comes from crates/link-service/src/version.rs.
//! After replies, update.rs chooses the receiver and checks handover timing.
use crate::sensors::particles;
#[cfg(not(hardware = "mb3"))]
use crate::{
    MODEL, motor, note, storage,
    ui::{display::DISPLAY, keys::read_panel},
};
use crate::{sensors::climate::TH_READING, status};
use embassy_futures::select::{Either3, Either4};
use embassy_time::{Duration, Timer};
use embedded_io_async::{Read, Write};
use purifier_boards::retained_state::note_step;
use purifier_core::boot::step;
#[cfg(hardware = "mb3")]
use {
    crate::{
        motor::{DEMAND_RPM, MOTOR_RPM, STANDSTILL},
        storage::settings::FullImageSettings,
    },
    core::sync::atomic::Ordering,
};

fn ms() -> u64 {
    embassy_time::Instant::now().as_millis()
}

pub(super) async fn run(
    mut uart: embassy_stm32::usart::BufferedUart<'static>,
    app: &mut purifier::Appliance,
    #[cfg(hardware = "mb3")] mut sensor: embassy_stm32::gpio::Output<'static>,
    #[cfg(not(hardware = "mb3"))] mut ports: purifier_boards::Ports,
    #[cfg(not(hardware = "mb3"))] store: &mut storage::PrefixSettings,
    #[cfg(not(hardware = "mb3"))] panel: &mut purifier_ui::panel::ProductPanel,
) {
    #[cfg(hardware = "mb3")]
    {
        use purifier_core::{Controller, SpeedTable};
        let table = crate::motor::motor_params()
            .and_then(|motor| SpeedTable::new(purifier_boards::speed_table(), motor));
        // Accept early commands, but never announce ON on the assumption that it was saved.
        *app.controller_mut() = Controller::new(purifier_boards::boot_settings(), table);
        // No demand until the EEPROM read-out is settled: a unit that was off must not run the
        // motor in between.
        DEMAND_RPM.store(0, Ordering::Relaxed);
    }
    #[cfg(hardware = "mb3")]
    let mut full_image = FullImageSettings::default();
    #[cfg(hardware = "mb3")]
    let mut presentation = crate::ui::effects::PanelPublisher::new(app.settings().power);
    #[cfg(hardware = "mb3")]
    let mut door_was_open = false;

    #[cfg(not(hardware = "mb3"))]
    let mut keys = purifier_ui::panel::Controls::new(purifier::product(MODEL));
    #[cfg(not(hardware = "mb3"))]
    let mut gestures = product_inputs::Gestures::new();
    #[cfg(not(hardware = "mb3"))]
    let mut next_frame = 0;
    let mut input = [0u8; 128];
    let mut output = [0u8; link_service::LINE_OUT];
    let mut read_errors = 0u32;
    loop {
        let now = purifier_core::Instant::from_millis(ms());
        let deadline = app.deadline(now);
        // Keep receiving and recovery deadlines independent of radio traffic.
        #[cfg(hardware = "mb3")]
        let deadline = if app.link().particles.as_ref().is_some_and(|p| p.busy()) {
            deadline.min(now.as_millis().saturating_add(5))
        } else {
            deadline
        };
        #[cfg(not(hardware = "mb3"))]
        let deadline = deadline.min(now.as_millis().saturating_add(5));
        let event = purifier_runtime::wait(
            uart.read(&mut input),
            particles::ready(),
            TH_READING.wait(),
            #[cfg(hardware = "mb3")]
            crate::ui::panel::PANEL_EFFECTS.receive(),
            #[cfg(not(hardware = "mb3"))]
            crate::ui::keys::ready(),
            status::changed(),
            Timer::at(embassy_time::Instant::from_millis(deadline)),
        )
        .await;
        note_step(step::INPUT);
        let now_ms = ms();
        #[cfg(hardware = "mb3")]
        let nv_handed_over = full_image.restore_ready(app);
        #[cfg(hardware = "mb3")]
        let (supervisor, refusal, powered_before_input) = {
            let supervisor = status::take();
            let door_open = supervisor.now.door_open;
            let refusal = crate::motor::door_confirmed_open();
            app.link_mut().model_state.power_refused = refusal;
            let powered_before_input = app.settings().power;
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

            (supervisor, refusal, powered_before_input)
        };
        let mut th_woke_with = None;

        #[cfg(hardware = "mb3")]
        let mut effect_woke_with = None;
        // contacts() consumes latched edges. Preserve them for the control
        // decision even if the door has closed again by the end of the pass.
        #[cfg(not(hardware = "mb3"))]
        let mut input_contacts = 0;
        match event {
            Either4::First(Ok(n)) => {
                #[cfg(not(hardware = "mb3"))]
                {
                    input_contacts = motor::contacts();
                    if input_contacts != 0 {
                        app.invalidate_filter_tag();
                    }
                }
                #[cfg(hardware = "mb3")]
                {
                    app.link_mut()
                        .observe_standstill(STANDSTILL.load(Ordering::Relaxed));
                    app.link_mut().observe_filter_tag(
                        supervisor.now.door_open,
                        crate::storage::tag_task::latest().is_some(),
                    );
                }
                app.receive(now_ms, &input[..n]);
            }
            Either4::First(Err(_)) => {
                app.link_mut().receive_error();
                read_errors = read_errors.saturating_add(1);
                if read_errors.is_power_of_two() {
                    defmt::warn!("host UART read errors: {}", read_errors);
                }
                Timer::after(Duration::from_millis(10)).await;
            }

            Either4::Second(Either3::Second(reading)) => th_woke_with = Some(reading),
            Either4::Second(Either3::First(())) => {}
            #[cfg(hardware = "mb3")]
            Either4::Second(Either3::Third(effect)) => effect_woke_with = Some(effect),
            #[cfg(not(hardware = "mb3"))]
            Either4::Second(_) => {}
            Either4::Third(()) | Either4::Fourth(()) => {}
        }
        let climate = th_woke_with.or_else(|| TH_READING.try_take());
        note_step(step::CONTROL);
        particles::drain(app);
        if let Some((at, reading)) = climate {
            app.climate(at, reading);
        }
        #[cfg(hardware = "mb3")]
        let (contacts, feedback) = {
            crate::ui::effects::consume(app, effect_woke_with);
            // A toggle action or delayed key must not bypass a refused power SET.
            if crate::motor::take_contact_stop()
                || (refusal && !powered_before_input && app.settings().power)
            {
                let _ = app
                    .controller_mut()
                    .apply(purifier_core::Request::SetPower(false));
            }
            full_image.observe(app);
            if nv_handed_over {
                // The full-image store already restored untouched settings.
                app.restore(None);
            }
            let word = MOTOR_RPM.load(Ordering::Relaxed);
            let applied = crate::motor::APPLIED_HZ
                .load(Ordering::Relaxed)
                .saturating_mul(purifier_boards::RPM_PER_HZ);
            (
                u8::from(supervisor.now.door_open),
                purifier::Feedback {
                    applied: purifier_core::profile::Rpm::new(applied),
                    measured: (word != 0).then_some(word as u16),
                    stopped: STANDSTILL.load(Ordering::Relaxed),
                    supervisor,
                },
            )
        };
        #[cfg(not(hardware = "mb3"))]
        let (contacts, feedback) = {
            #[cfg(any(hardware = "za1", hardware = "meb1"))]
            {
                let link = app.link_mut();
                if let Some(sample) = crate::sensors::gas::TVOC.try_take() {
                    if let Some(sources) = link.air.as_mut() {
                        sources.local_gas(sample.index, sample.ppb, sample.at_ms);
                    }
                    // Only the mapped history record may be checkpointed.
                    #[cfg(hardware = "za1")]
                    if sample.index.is_some() {
                        store.note_gas(sample.history);
                    }
                }
                // A missing or expired sensor has no secondary reading,
                // even when an external source still contributes to Auto.
                link.model_state.gas = link.air.as_ref().and_then(|air| air.index(now_ms));
            }
            read_panel(app, panel, &mut keys, &mut gestures, now_ms);
            let contacts = input_contacts | motor::contacts();
            storage::tag_task::update(app, contacts != 0);
            (contacts, motor::feedback())
        };
        let decision = app.control(now_ms, contacts, feedback);
        let settings = app.settings();
        let snap = decision.snapshot;
        #[cfg(hardware = "mb3")]
        let snap = {
            sensor.set_level(decision.outputs.sensor.into());
            DEMAND_RPM.store(
                decision.speed.map_or(0, purifier_core::profile::Rpm::get),
                Ordering::Relaxed,
            );
            crate::ui::indicators::show(decision.indicator.0, decision.indicator.1);
            crate::storage::filter::note_air(decision.local_air);
            // The full EEPROM image owns these counters and the tag pages.
            let snap = link_service::Snapshot {
                filter: crate::storage::filter::life(),
                nvm_fault: crate::storage::eeprom::fault(),
                filter_tag: crate::storage::tag_task::observed().map(|tag| {
                    link_service::FilterTag {
                        uid: tag.uid,
                        pages: tag.pages,
                    }
                }),
                ..snap
            };
            if settings.power && !presentation.was_powered && nv_handed_over {
                status::wake();
            }
            let hold = app.link().update_hold();
            crate::ui::effects::publish_panel(
                app.link_mut(),
                settings,
                &snap,
                &mut presentation,
                now_ms,
                hold,
            );
            snap
        };
        #[cfg(not(hardware = "mb3"))]
        {
            motor::request(&decision);
            ports.sensor(decision.outputs.sensor);
            ports.lights(decision.outputs.lights);
            if let Some(tone) = decision.outputs.tone {
                ports.tone(tone.notes(purifier::voice(MODEL)));
            }
        }
        particles::send(app, now_ms, decision.outputs.ask);
        send_replies(&mut uart, app.link_mut(), settings, snap, &mut output).await;
        #[cfg(hardware = "mb3")]
        super::update::slot_loader(app.link_mut(), &mut uart).await;
        #[cfg(not(hardware = "mb3"))]
        {
            super::update::start_receiver_if_ready(app.link(), ms()).await;
            let now = now_ms;
            note::step(note::STORAGE);
            store.observe(app);
            note::step(note::DISPLAY);
            if now >= next_frame {
                let mut status = panel.status_from_link(now, app.link_mut(), settings, &snap);
                if app.link().model_state.fahrenheit {
                    status.temp_unit = purifier_ui::panel::TempUnit::Fahrenheit;
                    status.temp = snap.temp.map(|v| status.temp_unit.from_tenths_c(v));
                }
                DISPLAY.signal(panel.snapshot(status));
                if panel.take_chirp() {
                    ports.tone(purifier_profiles::tone::Tone::Key.notes(purifier::voice(MODEL)));
                }
                next_frame = ms().saturating_add(50);
            }
            note::step(note::IDLE);
        }
    }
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
        note_step(step::HOST);
        if !matches!(
            embassy_time::with_timeout(Duration::from_millis(60), uart.write_all(frame)).await,
            Ok(Ok(()))
        ) {
            Timer::after(Duration::from_millis(10)).await;
            break;
        }
    }
}
