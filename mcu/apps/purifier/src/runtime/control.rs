//! One Embassy control task for every OLED purifier. It awaits UART, sensor,
//! panel and supervisor events, consumes a coherent snapshot and sends replies.
//! ports.rs starts the independent sensor, key, storage, display and motor tasks.
//! This loop orders their messages against UART input. It never waits for a
//! motor pass. The motor executor in ../motor.rs enforces the interlocks.
//! storage/settings/full_image.rs handles commands during the 3H EEPROM read.
//! storage/settings/prefix.rs restores the other boards before joining this loop.
//! The installed version comes from crates/link-service/src/version.rs.
//! After replies, update.rs chooses the receiver and checks handover timing.
#[cfg(not(hardware = "mb3"))]
use crate::{
    MODEL, motor, note,
    sensors::particles::{PARTICLES, ParticleInput},
    storage,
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
        sensors::particles::{PM_READING, ParticleReading},
        storage::settings::FullImageSettings,
    },
    core::sync::atomic::Ordering,
    link_service::{Snapshot, curve_state},
    purifier_runtime::{Effects, Inputs},
};

fn ms() -> u64 {
    embassy_time::Instant::now().as_millis()
}

pub(super) async fn run(
    mut uart: embassy_stm32::usart::BufferedUart<'static>,
    app: &mut purifier::Appliance,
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
    let mut was_powered = app.settings().power;
    #[cfg(hardware = "mb3")]
    let mut door_was_open = false;
    #[cfg(hardware = "mb3")]
    let mut last_particles: Option<ParticleReading> = None;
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
        // GPIO keys and streaming particle bytes also need a pass every 5 ms.
        #[cfg(not(hardware = "mb3"))]
        let deadline = deadline.min(now.as_millis().saturating_add(5));
        let event = purifier_runtime::wait(
            uart.read(&mut input),
            #[cfg(hardware = "mb3")]
            PM_READING.wait(),
            #[cfg(not(hardware = "mb3"))]
            PARTICLES.ready_to_receive(),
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
        let mut pm_woke_with = None;
        #[cfg(hardware = "mb3")]
        let mut effect_woke_with = None;
        match event {
            Either4::First(Ok(n)) => {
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
                read_errors = read_errors.saturating_add(1);
                if read_errors.is_power_of_two() {
                    defmt::warn!("host UART read errors: {}", read_errors);
                }
                Timer::after(Duration::from_millis(10)).await;
            }

            Either4::Second(Either3::Second(reading)) => th_woke_with = Some(reading),
            #[cfg(hardware = "mb3")]
            Either4::Second(Either3::First(reading)) => pm_woke_with = Some(reading),
            #[cfg(hardware = "mb3")]
            Either4::Second(Either3::Third(effect)) => effect_woke_with = Some(effect),
            #[cfg(not(hardware = "mb3"))]
            Either4::Second(_) => {}
            Either4::Third(()) | Either4::Fourth(()) => {}
        }
        let climate = th_woke_with.or_else(|| TH_READING.try_take());
        note_step(step::CONTROL);
        #[cfg(hardware = "mb3")]
        let snap = {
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
            // Take the newest pending reading even if the host UART woke the task.
            let new_particles = PM_READING.try_take().or(pm_woke_with).and_then(|frame| {
                // An identity answer updates the serial without acquiring a new sample.
                let previous = last_particles.replace(frame);
                previous
                    .is_none_or(|previous| previous.sequence != frame.sequence)
                    .then_some(frame)
            });

            let climate = climate.map(|(at, v)| (at, (v.temp_decic, v.rh_permille)));
            let (mut snap, curve_out) = update_demand(
                app,
                Inputs {
                    now_ms,
                    nv_handed_over,
                    supervisor,
                    pm: new_particles
                        .as_ref()
                        .map(|frame| (frame.at_ms, frame.pm25)),
                    pm_held: false,
                    climate,
                },
                new_particles.as_ref(),
                last_particles.as_ref(),
            );
            let settings = app.settings();
            if settings.power && !was_powered && nv_handed_over {
                // Restoring ON can leave a one-pass power dip in the ramp.
                // Recheck demand even with a silent host and no filter reading.
                status::wake();
            }
            let hold = app.link().update_hold();
            crate::ui::effects::publish_panel(
                app.link_mut(),
                settings,
                &snap,
                &mut was_powered,
                now_ms,
                hold,
            );
            // After the panel: the record carries the settings that go out with this pass.
            snap.curve = Some(curve_state(app.controller(), curve_out));

            snap
        };
        #[cfg(not(hardware = "mb3"))]
        let snap = {
            for _ in 0..64 {
                let Ok(input) = PARTICLES.try_receive() else {
                    break;
                };
                match input {
                    ParticleInput::Byte { at_ms, byte } => app.particle_byte(at_ms, byte),
                    ParticleInput::UartError => app.particle_uart_error(),
                }
            }
            if let Some((at, reading)) = climate {
                app.climate(at, reading);
            }
            #[cfg(hardware = "za1")]
            if let Some((tvoc, history)) = crate::sensors::gas::TVOC.try_take() {
                app.link_mut().model_state.gas = tvoc;
                if tvoc.is_some() {
                    store.note_gas(history);
                }
            }
            read_panel(app, panel, &mut keys, &mut gestures, now_ms);
            let contacts = motor::contacts();
            storage::tag_task::update(app, contacts != 0);
            let decision = app.control(now_ms, contacts, motor::feedback());
            motor::request(&decision);
            ports.sensor(decision.outputs.sensor);
            ports.lights(decision.outputs.lights);
            #[cfg(any(hardware = "mb5", hardware = "vb4"))]
            if let Some(bytes) = decision.outputs.ask {
                ports.pm_write(&bytes);
            }
            if let Some(tone) = decision.outputs.tone {
                ports.tone(tone.notes(purifier::voice(MODEL)));
            }

            decision.snapshot
        };

        if app.link().host_acknowledged() {
            crate::health::note_host_answer();
        }
        let settings = app.settings();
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

#[cfg(hardware = "mb3")]
/// Publish this cycle's air sample and requested speed together in thread mode.
/// MotorPort::apply enforces the interlocks.
/// Follow Cycle::step in mcu/crates/purifier-runtime/src/cycle.rs to
/// CurveRun::step in curve_run.rs. The interrupt in motor.rs reads DEMAND_RPM
/// through motor/door.rs::requested so a cancelled request cannot restart the fan.
fn update_demand(
    app: &mut purifier::Appliance,
    inputs: Inputs,
    new_particles: Option<&ParticleReading>,
    last_particles: Option<&ParticleReading>,
) -> (Snapshot, link_service::CurveOutput) {
    let supervisor = inputs.supervisor;
    let coarse = new_particles.and_then(|frame| frame.coarse);
    let Effects {
        air,
        th,
        pm_fault,
        th_fault,
        curve_out,
        led,
        duty,
        rpm,
    } = app.step_with_coarse(inputs, coarse);
    crate::storage::filter::note_pm(air.pm25);
    DEMAND_RPM.store(
        rpm.map_or(0, purifier_core::profile::Rpm::get),
        Ordering::Relaxed,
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
    let particles =
        last_particles.map_or_else(link_service::Particles::default, |frame| frame.particles);
    let snap = Snapshot {
        filter: crate::storage::filter::life(),
        temp: th.map(|v| v.0),
        rh: th.map(|v| v.1),
        th_fault,
        nvm_fault: crate::storage::eeprom::fault(),
        door_open: supervisor.now.door_open,
        stall_backoff: supervisor.now.stall_backoff,
        latched: supervisor.now.latched,
        pm25: pm,
        display_pm10: pm.and_then(|_| last_particles.and_then(|frame| frame.display_pm10)),
        pm_fault,
        curve: None,
        motor,
        filter_tag: crate::storage::tag_task::observed().map(|tag| link_service::FilterTag {
            uid: tag.uid,
            pages: tag.pages,
        }),
        particles: if pm.is_some() {
            particles
        } else {
            particles.stale()
        },
    };

    (snap, curve_out)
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
