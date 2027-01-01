//! One owner of control state, commanded by timestamped input and the host.
//! ports.rs transfers physical resources to independent workers. A pass
//! invalidates old authorizations before applying input, advances the
//! controller once, then publishes outputs and replies. The motor interrupt
//! enforces the interlocks even while the host UART is stalled.
//! The transport selected in mod.rs consumes the host input and sends
//! one reply in radio/queued.rs or radio/timed.rs.
use super::radio::Radio;
use crate::{
    motor,
    sensors::{climate::TH_READING, particles},
    status, storage,
    ui::{keys, panel::Panel},
};
use embassy_futures::select::{Either3, Either4};
use embassy_time::{Duration, Timer};
use embedded_io_async::Read;
use purifier_boards::retained_state::note_step;
use purifier_core::boot::step;

fn ms() -> u64 {
    embassy_time::Instant::now().as_millis()
}

pub(super) async fn run(
    mut uart: embassy_stm32::usart::BufferedUart<'static>,
    app: &mut purifier::Appliance,
    mut ports: purifier_boards::Ports,
    store: &mut storage::Settings,
    panel: &mut Panel,
) {
    let mut radio = Radio::new(app);
    let mut input = [0u8; 128];
    let mut read_errors = 0u32;
    let mut previous_contacts = 0;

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
        let pending = radio.pending();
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
                radio.receive_error(app);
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
        let snap = purifier_runtime::pass::run(&mut BufferedPass {
            now_ms: ms(),
            app,
            ports: &mut ports,
            store,
            panel,
            bytes,
            radio: &mut radio,
            climate,
            previous_contacts: &mut previous_contacts,
            refusal: false,
            powered_before_input: false,
        });
        radio.finish(&mut uart, app, snap, &mut input).await;
        note_step(step::IDLE);
    }
}

/// Borrows the task's resources for one synchronous pass. No queues or
/// peripheral buffers are copied into a per-event snapshot.
struct BufferedPass<'a> {
    now_ms: u64,
    app: &'a mut purifier::Appliance,
    ports: &'a mut purifier_boards::Ports,
    store: &'a mut storage::Settings,
    panel: &'a mut Panel,
    bytes: Option<&'a [u8]>,
    radio: &'a mut Radio,
    climate: Option<purifier_sensors::climate::Sample>,
    previous_contacts: &'a mut u8,
    refusal: bool,
    powered_before_input: bool,
}

impl purifier_runtime::pass::Adapter for BufferedPass<'_> {
    type Output = link_service::Snapshot;

    fn restore(&mut self) {
        self.store.advance(self.now_ms, self.app);
    }

    fn contacts(&mut self) -> u8 {
        motor::contacts()
    }

    fn host(&mut self, open: u8) {
        let app = &mut *self.app;
        if open != 0 {
            app.invalidate_filter_tag();
            storage::tag_task::invalidate();
        } else if self.store.startup_resolved() {
            storage::tag_task::read(app);
        }
        self.refusal = motor::door_confirmed_open();
        self.powered_before_input = app.settings().power;
        app.link_mut().model_state.power_refused = self.refusal || app.refuses_power(open);
        self.radio
            .receive(self.now_ms, app, open, self.refusal, self.bytes);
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
        self.store.checkpoint_preferences(app);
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
        if self.store.startup_resolved() {
            storage::tag_task::submit(app, contacts != 0);
            self.store.checkpoint_filter(app);
        }
        let mut settings = app.settings();
        if !self.radio.display_enabled() {
            settings.brightness = 0;
        }
        let snap = link_service::Snapshot {
            filter_tag: storage::tag_task::observation(app),
            ..decision.snapshot
        };
        let identify = self.panel.publish(app.link_mut(), settings, &snap, now_ms);
        if let Some(tone) =
            purifier::audible_feedback(decision.outputs.tone, identify, app.link().update_hold())
        {
            self.ports
                .speaker
                .start(tone.notes(purifier::sounds(crate::MODEL)));
        }
        snap
    }
}
