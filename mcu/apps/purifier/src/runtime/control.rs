//! One owner of control state, commanded by timestamped input and the host.
//! ports.rs transfers physical resources to independent workers. A pass
//! invalidates old authorizations before applying input, advances the
//! controller once, then publishes outputs and replies. The motor interrupt
//! enforces the interlocks even while the host UART is stalled.
//! See `../miio/mod.rs` for both UART inputs and `send_reply` below for
//! the buffered write after the control decision.
use crate::{
    motor,
    sensors::{climate::TH_READING, particles},
    status, storage,
    ui::{keys, panel::Panel},
};
use core::sync::atomic::Ordering;
use embassy_futures::select::{Either3, Either4};
use embassy_time::{Duration, Timer};
use embedded_io_async::{Read, Write};
use purifier_boards::retained_state::note_step;
use purifier_core::boot::step;
use purifier_profiles::tone::Tone;

fn ms() -> u64 {
    embassy_time::Instant::now().as_millis()
}

trait Radio {
    fn factory(&mut self) -> Option<&mut purifier::FactoryHal>;
}

#[cfg(not(factory_hal))]
struct PropertiesRadio;

#[cfg(not(factory_hal))]
impl Radio for PropertiesRadio {
    #[inline(always)]
    fn factory(&mut self) -> Option<&mut purifier::FactoryHal> {
        None
    }
}

#[cfg(factory_hal)]
impl Radio for purifier::FactoryHal {
    #[inline(always)]
    fn factory(&mut self) -> Option<&mut purifier::FactoryHal> {
        Some(self)
    }
}

pub(super) async fn run(
    mut uart: embassy_stm32::usart::BufferedUart<'static>,
    app: &mut purifier::Appliance,
    mut ports: purifier_boards::Ports,
    store: &mut storage::Settings,
    panel: &mut Panel,
) {
    #[cfg(factory_hal)]
    let mut radio = purifier::FactoryHal::for_selected_product(app);
    #[cfg(not(factory_hal))]
    let mut radio = PropertiesRadio;
    let mut input = [0u8; 128];
    let mut output = [0u8; link_service::LINE_OUT];
    let mut read_errors = 0u32;
    let mut restored = false;
    let mut previous_contacts = 0;
    let mut pending = 0;
    let mut transmit_boundary_lost = false;

    loop {
        let now = purifier_core::Instant::from_millis(ms());
        // Bound time between visits even with a silent radio. Cooperative
        // delivery samples the next ready input at each tick. The motor and
        // its hardware deadline remain independent in either schedule.
        #[cfg(execution = "async_tasks")]
        let wake = {
            let deadline = app.deadline(now).min(now.as_millis().saturating_add(5));
            Timer::at(embassy_time::Instant::from_millis(deadline))
        };
        #[cfg(execution = "cooperative")]
        let wake = {
            let deadline = app.deadline(now).min(now.as_millis().saturating_add(1));
            Timer::at(embassy_time::Instant::from_millis(deadline)).await;
            core::future::ready(())
        };
        let event = if pending != 0 {
            Either4::First(Ok(pending))
        } else {
            purifier_runtime::wait(
                uart.read(&mut input),
                particles::ready(),
                TH_READING.wait(),
                keys::ready(),
                status::changed(),
                wake,
            )
            .await
        };
        note_step(step::INPUT);
        let mut climate = None;
        let bytes = match event {
            Either4::First(Ok(n)) => Some(&input[..n]),
            Either4::First(Err(_)) => {
                if let Some(factory) = radio.factory() {
                    factory.receive_error();
                } else {
                    app.link_mut().receive_error();
                }
                read_errors = read_errors.saturating_add(1);
                if read_errors.is_power_of_two() {
                    defmt::warn!("host UART read errors: {}", read_errors);
                }
                Timer::after(Duration::from_millis(10)).await;
                None
            }
            Either4::Second(Either3::Second(reading)) => {
                climate = Some(reading);
                None
            }
            _ => None,
        };
        let mut frame = None;
        let mut consumed = 0;
        let snap = purifier_runtime::pass::run(&mut BufferedPass {
            now_ms: ms(),
            app,
            ports: &mut ports,
            store,
            panel,
            bytes,
            radio: &mut radio,
            factory_frame: &mut frame,
            consumed: &mut consumed,
            climate,
            restored: &mut restored,
            previous_contacts: &mut previous_contacts,
            refusal: false,
            powered_before_input: false,
        });
        if let Some(factory) = radio.factory() {
            factory.set_snapshot(snap);
            pending = bytes.map_or(0, |bytes| bytes.len().saturating_sub(consumed));
            if let Some(frame) = frame {
                note_step(step::HOST);
                let transmit = async {
                    if transmit_boundary_lost {
                        // Close an incomplete outgoing line before a new frame.
                        uart.write_all(b"\r").await?;
                    }
                    uart.write_all(frame.as_bytes()).await
                };
                transmit_boundary_lost = !matches!(
                    embassy_time::with_timeout(Duration::from_millis(60), transmit).await,
                    Ok(Ok(())),
                );
                if transmit_boundary_lost {
                    // The peer must start another exchange. Never replay a
                    // command that may already have changed the appliance.
                    factory.receive_error();
                    pending = 0;
                }
            }
            if pending != 0 {
                input.copy_within(consumed..consumed + pending, 0);
            }
        } else {
            let settings = app.settings();
            send_reply(&mut uart, app.link_mut(), settings, snap, &mut output).await;
            super::update::handover(app.link_mut(), &mut uart).await;
        }
        note_step(step::IDLE);
    }
}

/// Borrows the task's resources for one synchronous pass. No queues or
/// peripheral buffers are copied into a per-event snapshot.
struct BufferedPass<'a, R> {
    now_ms: u64,
    app: &'a mut purifier::Appliance,
    ports: &'a mut purifier_boards::Ports,
    store: &'a mut storage::Settings,
    panel: &'a mut Panel,
    bytes: Option<&'a [u8]>,
    radio: &'a mut R,
    factory_frame: &'a mut Option<miot_session::Frame>,
    consumed: &'a mut usize,
    climate: Option<purifier_sensors::climate::Sample>,
    restored: &'a mut bool,
    previous_contacts: &'a mut u8,
    refusal: bool,
    powered_before_input: bool,
}

impl<R: Radio> purifier_runtime::pass::Adapter for BufferedPass<'_, R> {
    type Output = link_service::Snapshot;

    fn restore(&mut self) {
        if !*self.restored && self.store.restore_ready(self.app) {
            storage::filter_mirror::restore(self.app);
            *self.restored = true;
        }
    }

    fn contacts(&mut self) -> u8 {
        motor::contacts()
    }

    fn host(&mut self, open: u8) {
        let app = &mut *self.app;
        if open != 0 {
            app.invalidate_filter_tag();
            storage::tag_task::invalidate();
        } else if *self.restored {
            storage::tag_task::read(app);
        }
        self.refusal = motor::door_confirmed_open();
        self.powered_before_input = app.settings().power;
        app.link_mut().model_state.power_refused = self.refusal || app.refuses_power(open);
        if let Some(factory) = self.radio.factory() {
            let current = storage::tag_task::observation(app).is_some_and(|tag| tag.use_readable);
            let refused = self.refusal || open != 0 || app.refuses_power(open);
            (*self.consumed, *self.factory_frame) = factory.service(
                self.now_ms,
                app,
                purifier::FactoryHalInputs {
                    doors_open: open != 0 || self.refusal,
                    motor_latched: status::latched(),
                    refuses_power: refused,
                    current_tag_readable: current,
                },
                self.bytes.unwrap_or_default(),
            );
            app.link_mut().model_state.fahrenheit = factory.fahrenheit();
        } else if let Some(bytes) = self.bytes {
            let current = storage::tag_task::observation(app).is_some_and(|tag| tag.use_readable);
            app.link_mut()
                .observe_interlocks(open != 0 || self.refusal, crate::status::latched());
            app.link_mut()
                .observe_standstill(motor::STANDSTILL.load(Ordering::Relaxed));
            app.link_mut().observe_filter_tag(open != 0, current);
            app.receive(self.now_ms, bytes);
        }
    }

    fn sensors(&mut self) {
        let app = &mut *self.app;
        #[cfg(sgp30)]
        let now_ms = self.now_ms;
        note_step(step::CONTROL);
        particles::drain(app);
        if let Some((at, reading)) = self.climate.take().or_else(|| TH_READING.try_take()) {
            app.climate(at, reading);
        }
        #[cfg(sgp30)]
        {
            let link = app.link_mut();
            if let Some(sample) = crate::sensors::gas::TVOC.try_take() {
                if let Some(sources) = link.air.as_mut() {
                    sources.local_gas(sample.index, sample.ppb, sample.at_ms);
                }
                // Only the mapped history record may be checkpointed.
                if sample.index.is_some() {
                    self.store.note_gas(sample.history);
                }
            }
            // A missing or expired sensor has no secondary reading,
            // even when an external source still contributes to Auto.
            link.model_state.gas = link.air.as_ref().and_then(|air| air.index(now_ms));
        }
    }

    fn operator(&mut self, contacts: u8) {
        let app = &mut *self.app;
        let now_ms = self.now_ms;
        if contacts != 0 {
            app.invalidate_filter_tag();
            storage::tag_task::invalidate();
        }
        if contacts != *self.previous_contacts {
            self.panel.local_input(now_ms);
            *self.previous_contacts = contacts;
        }
        if let Some(seconds) = app.link_mut().take_filter_use()
            && contacts == 0
        {
            app.set_filter_use(seconds);
        }
        if app.link_mut().take_update_silence() {
            // Silence the timer before publishing the stop request to the
            // motor interrupt. An executor wakeup can land after the stop.
            self.ports.speaker.stop();
        }
        self.panel.consume(app, now_ms, contacts & 1 != 0);
        if motor::take_contact_stop()
            || (self.refusal && !self.powered_before_input && app.settings().power)
        {
            let _ = app
                .controller_mut()
                .apply(purifier_core::Request::SetPower(false));
        }
    }

    fn apply(&mut self, contacts: u8) -> Self::Output {
        let app = &mut *self.app;
        let now_ms = self.now_ms;
        if *self.restored {
            self.store.observe(app);
        }
        let decision = app.control(now_ms, contacts, motor::feedback());
        motor::request(&decision);
        if self.ports.sensor(decision.outputs.sensor)
            && let Some(particles) = app.link_mut().particles.as_mut()
        {
            // The input timestamp precedes processing and possible IRQs.
            // Only the pin write establishes the start of the low interval.
            particles.control_fell(ms());
        }
        self.ports.lights(decision.outputs.lights);
        particles::send(app, now_ms, decision.outputs.ask);
        if *self.restored {
            storage::tag_task::submit(app, contacts != 0);
            storage::filter_mirror::observe(app);
        }
        let mut settings = app.settings();
        if self
            .radio
            .factory()
            .is_some_and(|factory| !factory.display_enabled())
        {
            settings.brightness = 0;
        }
        let snap = link_service::Snapshot {
            filter_tag: storage::tag_task::observation(app),
            ..decision.snapshot
        };
        let identify = self.panel.publish(app.link_mut(), settings, &snap, now_ms);
        let cue = if identify {
            Some(Tone::Key)
        } else {
            decision.outputs.tone
        };
        if let Some(tone) = cue
            && !app.link().update_hold()
        {
            self.ports
                .speaker
                .start(tone.notes(purifier::sounds(crate::MODEL)));
        }
        snap
    }
}

/// Sending a line arms the peer wait in miio-device/src/device/send.rs.
/// Return to input and handover after one write, even on a congested link.
async fn send_reply(
    uart: &mut impl Write,
    link: &mut link_service::HostLink,
    settings: purifier_core::Settings,
    snap: link_service::Snapshot,
    output: &mut [u8; link_service::LINE_OUT],
) {
    if let Some(frame) = link.poll_tx(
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
        }
    }
}
