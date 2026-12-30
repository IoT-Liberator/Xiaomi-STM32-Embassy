//! One owner of control state, commanded by timestamped input and the host.
//! ports.rs transfers physical resources to independent workers. A pass
//! invalidates old authorizations before applying input, advances the
//! controller once, then publishes outputs and replies. The motor interrupt
//! enforces the interlocks even while the host UART is stalled.
use crate::{
    motor,
    sensors::{climate::TH_READING, particles},
    status, storage,
    ui::{buzzer, keys, panel::Panel},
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

pub(super) async fn run(
    mut uart: embassy_stm32::usart::BufferedUart<'static>,
    app: &mut purifier::Appliance,
    mut ports: purifier_boards::Ports,
    store: &mut storage::Settings,
    panel: &mut Panel,
) {
    let mut input = [0u8; 128];
    let mut output = [0u8; link_service::LINE_OUT];
    let mut read_errors = 0u32;
    let mut restored = false;
    let mut previous_contacts = 0;
    loop {
        let now = purifier_core::Instant::from_millis(ms());
        // Service the particle and panel deadlines even with a silent host.
        let deadline = app.deadline(now).min(now.as_millis().saturating_add(5));
        let event = purifier_runtime::wait(
            uart.read(&mut input),
            particles::ready(),
            TH_READING.wait(),
            keys::ready(),
            status::changed(),
            Timer::at(embassy_time::Instant::from_millis(deadline)),
        )
        .await;
        note_step(step::INPUT);
        let now_ms = ms();
        if !restored && store.restore_ready(app) {
            storage::filter::restore(app);
            restored = true;
        }

        let input_contacts = motor::contacts();
        if input_contacts != 0 {
            app.invalidate_filter_tag();
            storage::tag_task::invalidate();
        } else if restored {
            storage::tag_task::read(app);
        }
        let refusal = motor::door_confirmed_open();
        let powered_before_input = app.settings().power;
        app.link_mut().model_state.power_refused = refusal || app.refuses_power(input_contacts);
        let mut climate = None;
        match event {
            Either4::First(Ok(n)) => {
                let current = app.tag_known() && storage::tag_task::latest().is_some();
                app.link_mut()
                    .observe_standstill(motor::STANDSTILL.load(Ordering::Relaxed));
                app.link_mut()
                    .observe_filter_tag(input_contacts != 0, current);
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
            Either4::Second(Either3::Second(reading)) => climate = Some(reading),
            _ => {}
        }
        note_step(step::CONTROL);
        particles::drain(app);
        if let Some((at, reading)) = climate.or_else(|| TH_READING.try_take()) {
            app.climate(at, reading);
        }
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

        let contacts = input_contacts | motor::contacts();
        if contacts != 0 {
            app.invalidate_filter_tag();
            storage::tag_task::invalidate();
        }
        if contacts != previous_contacts {
            panel.local_input(now_ms);
            previous_contacts = contacts;
        }
        if let Some(seconds) = app.link_mut().take_filter_use()
            && contacts == 0
        {
            app.set_filter_use(seconds);
        }
        if app.link_mut().take_update_silence() {
            buzzer::silence();
        }
        panel.consume(app, now_ms, contacts & 1 != 0);
        if motor::take_contact_stop() || (refusal && !powered_before_input && app.settings().power)
        {
            let _ = app
                .controller_mut()
                .apply(purifier_core::Request::SetPower(false));
        }

        if restored {
            store.observe(app);
        }
        let decision = app.control(now_ms, contacts, motor::feedback());
        motor::request(&decision);
        ports.sensor(decision.outputs.sensor);
        ports.lights(decision.outputs.lights);
        particles::send(app, now_ms, decision.outputs.ask);
        if restored {
            storage::tag_task::submit(app, contacts != 0);
            storage::filter::observe(app);
        }
        let settings = app.settings();
        let snap = link_service::Snapshot {
            filter_tag: storage::tag_task::observed().map(|tag| link_service::FilterTag {
                uid: tag.uid,
                pages: tag.pages,
            }),
            ..decision.snapshot
        };
        let identify = panel.publish(app.link_mut(), settings, &snap, now_ms);
        if identify && !app.link().update_hold() {
            buzzer::tone(Tone::Key);
        } else if let Some(tone) = decision.outputs.tone {
            buzzer::tone(tone);
        }
        send_replies(&mut uart, app.link_mut(), settings, snap, &mut output).await;
        super::update::handover(app.link_mut(), &mut uart).await;
        note_step(step::IDLE);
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
