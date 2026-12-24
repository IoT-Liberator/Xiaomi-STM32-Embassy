//! Application of the four nominal-RPM boards. It writes no flash and has no way
//! into a loader, except on the 4 Pro.
#![no_std]
#![no_main]

#[cfg_attr(not(feature = "vb4"), path = "health_none.rs")]
mod health;
mod note;
mod storage;

use app_purifier::{Appliance, product};
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_time::{Instant, Timer};
use embedded_hal_async::i2c::I2c;
use link_service::{FwVersion, Identity, LINE_OUT};
use panel_service::{Controls, Effect, Host, ProductPanel};
use product_inputs::{Model, gas};
use purifier_ports::Ports;

#[cfg(feature = "meb1")]
const MODEL: Model = Model::Meb1;
#[cfg(feature = "meb1")]
use panel_service::art::ELITE as ART;
#[cfg(feature = "mb5")]
const MODEL: Model = Model::Mb5;
#[cfg(feature = "mb5")]
use panel_service::art::FOUR as ART;
#[cfg(feature = "vb4")]
const MODEL: Model = Model::Vb4;
#[cfg(feature = "vb4")]
use panel_service::art::FOUR_PRO as ART;
#[cfg(feature = "za1")]
const MODEL: Model = Model::Za1;
#[cfg(feature = "za1")]
use panel_service::art::SMARTMI as ART;

const TARGET: slot_image::product::Target = match MODEL {
    Model::Meb1 => slot_image::product::Target::Meb1,
    Model::Mb5 => slot_image::product::Target::Mb5,
    Model::Vb4 => slot_image::product::Target::Vb4,
    Model::Za1 => slot_image::product::Target::Za1,
};

// Kept by build.rs for xtask. The 4 and 4 Pro envelopes alone cannot tell
// whether a binary was linked for the correct set of peripherals.
#[unsafe(no_mangle)]
static PURIFIER_MODEL: [u8; env!("PRODUCT").len()] =
    *env!("PRODUCT").as_bytes().as_array().unwrap();

/// Marks an image that can go back to the original loader, in the ELF and in
/// the packed file.
#[cfg(feature = "vb4")]
#[unsafe(no_mangle)]
static PURIFIER_HANDS_OVER: [u8; 16] = *b"vb4 stock-loader";

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    stop(note::PANIC)
}

#[cortex_m_rt::exception]
unsafe fn HardFault(_frame: &cortex_m_rt::ExceptionFrame) -> ! {
    stop(note::FAULT)
}

#[cortex_m_rt::exception]
unsafe fn DefaultHandler(_irq: i16) {
    stop(note::FAULT)
}

/// Resets or stays stopped, see `purifier_ports::start`.
#[cfg(feature = "vb4")]
fn stop(why: u8) -> ! {
    purifier_ports::start::fault(why)
}

#[cfg(not(feature = "vb4"))]
fn stop(_why: u8) -> ! {
    cortex_m::interrupt::disable();
    purifier_ports::emergency_stop();
    loop {
        cortex_m::asm::wfi()
    }
}

fn ms() -> u64 {
    Instant::now().as_millis()
}

async fn climate(ports: &mut Ports) -> Option<product_inputs::Reading> {
    let (cmd, delay) = product_inputs::climate_request(MODEL);
    let mut buf = [0; 6];
    ports.climate().write(0x44, cmd).await.ok()?;
    if delay > 0 {
        Timer::after_millis(delay.into()).await;
    }
    ports.climate().read(0x44, &mut buf).await.ok()?;
    product_inputs::climate(MODEL, &buf).ok()
}

async fn init_gas(ports: &mut Ports) -> Option<bool> {
    let mut serial = [0; 9];
    let mut features = [0; 3];
    for (cmd, len) in gas::STARTUP {
        ports.climate().write(gas::ADDRESS, &cmd).await.ok()?;
        Timer::after_millis(10).await;
        match len {
            9 => ports.climate().read(gas::ADDRESS, &mut serial).await.ok()?,
            3 => ports
                .climate()
                .read(gas::ADDRESS, &mut features)
                .await
                .ok()?,
            _ => {}
        }
    }
    Some(gas::supports_compensation(
        gas::identify(&serial, &features).ok()?,
    ))
}

async fn gas_read(
    ports: &mut Ports,
    state: &mut product_inputs::Gas,
    reading: Option<product_inputs::Reading>,
) -> Option<u16> {
    ports
        .climate()
        .write(gas::ADDRESS, &gas::MEASURE)
        .await
        .ok()?;
    Timer::after_millis(gas::DELAY_MS.into()).await;
    let mut frame = [0; 6];
    ports.climate().read(gas::ADDRESS, &mut frame).await.ok()?;
    let result = state.sample(&frame, reading).ok()?;
    if let Some(cmd) = result.compensate {
        let _ = ports.climate().write(gas::ADDRESS, &cmd).await;
    }
    Some(result.tvoc)
}

/// The keys that are down, or None when that is not known.
async fn sample_keys(ports: &mut Ports, touch: &mut product_inputs::EliteTouch) -> Option<u8> {
    let mask = ports.buttons();
    if MODEL != Model::Meb1 {
        return Some(mask);
    }
    // The only input of this board is the controller's signal.
    if !touch.due(mask & 1 != 0) {
        return Some(0);
    }
    let mut raw = [0];
    let status = ports
        .climate()
        .write_read(
            product_inputs::ELITE_TOUCH_ADDRESS,
            &[product_inputs::ELITE_TOUCH_STATUS],
            &mut raw,
        )
        .await
        .ok()
        .map(|()| raw[0]);
    touch.read(status)
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let mut ports = purifier_ports::init();
    #[cfg(feature = "vb4")]
    purifier_ports::start::unmask();
    health::step();
    let cause = purifier_ports::take_reset_cause();
    let mut app = Appliance::new(
        MODEL,
        Identity {
            fw: FwVersion {
                major: env!("CARGO_PKG_VERSION_MAJOR").parse().unwrap(),
                minor: env!("CARGO_PKG_VERSION_MINOR").parse().unwrap(),
                patch: env!("CARGO_PKG_VERSION_PATCH").parse().unwrap(),
                build: link_service::build(option_env!("FIRMWARE_BUILD")),
            },
            image: Some(purifier_ports::program(TARGET)),
            uid: Some(purifier_ports::unique_id()),
            last_stop: Some(link_service::LastStop {
                cause,
                note: note::last(),
            }),
        },
        ms(),
    );
    app.link.product.reset_cause = cause;
    let mut keys = Controls::new(product(MODEL));
    let mut touch = product_inputs::EliteTouch::new();
    let mut gestures = product_inputs::Gestures::new();
    let mut panel = ProductPanel::new(product(MODEL), &ART);
    ports.oled_reset(true);
    Timer::after_millis(10).await;
    ports.oled_reset(false);
    Timer::after_millis(20).await;
    panel.ui().boot(ms());
    if let Some(cmd) = product_inputs::climate_start(MODEL) {
        let _ = ports.climate().write(0x44, &cmd).await;
    }
    let gas_feature = if MODEL == Model::Za1 {
        init_gas(&mut ports).await
    } else {
        None
    };
    let mut store = storage::Storage::new();
    health::step();
    store.load(&mut ports, &mut app).await;
    health::step();
    let mut gas_state = store.gas();
    let mut tx = [0; LINE_OUT];
    let mut next_climate = 0;
    let mut next_frame = 0;
    let mut health = health::Health::new();
    loop {
        let now = ms();
        health.pass(now, &app);
        note::step(note::INPUT);
        // Drain a bounded chunk from each RX ring even on a permanently busy link.
        for _ in 0..128 {
            let Some(b) = ports.uart_read() else { break };
            app.receive(now, &[b]);
        }
        for _ in 0..64 {
            let Some(b) = ports.pm_read() else { break };
            app.particle_byte(now, b);
        }
        let enabled = app.link.product.gestures && !app.link.update_hold();
        if !enabled {
            gestures = product_inputs::Gestures::new();
            keys.gesture(false, None, &mut app.ctl);
        }
        while let Some(b) = ports.gesture_read() {
            if let Some(id) = gestures.push(b, enabled)
                && let Some(effect) = keys.gesture(enabled, Some(id), &mut app.ctl)
            {
                panel.feedback(now, effect, &mut app.link);
            }
        }
        note::step(note::KEYS);
        if !app.link.update_hold() {
            match sample_keys(&mut ports, &mut touch).await {
                None => keys.unknown(now),
                Some(mask) => {
                    keys.set_host(if app.link.extended() {
                        Host::Extended
                    } else if app.link.plain_host(now) {
                        Host::Original
                    } else {
                        Host::Unknown
                    });
                    if let Some(effect) = keys.sample(now, mask, &mut app.ctl) {
                        app.key_pressed();
                        if effect == Effect::FactoryReset {
                            app.factory_reset();
                        }
                        panel.feedback(now, effect, &mut app.link);
                    }
                }
            }
            panel.holding(now, keys.held(now, app.ctl.settings()), &app.link);
            if keys.take_plasma_toggle() {
                app.link.product.plasma ^= true;
            }
        }
        note::step(note::CONTROL);
        let decision = app.step(now, ports.interlocks(), ports.pulses());
        ports.drive(decision.speed);
        ports.sensor(decision.outputs.sensor);
        #[cfg(feature = "meb1")]
        ports.motor(decision.outputs.rail, decision.outputs.release);
        #[cfg(any(feature = "mb5", feature = "vb4"))]
        ports.aux(decision.outputs.rail, decision.outputs.light);
        #[cfg(any(feature = "mb5", feature = "vb4"))]
        if let Some(bytes) = decision.outputs.ask {
            ports.pm_write(&bytes);
        }
        #[cfg(not(feature = "za1"))]
        ports.charge(decision.outputs.ionizer, decision.outputs.uv);
        if let Some(tone) = decision.outputs.tone {
            ports.tone(tone.notes(app_purifier::voice(MODEL)));
        }
        #[cfg(feature = "vb4")]
        if app.link.handover_due(now) {
            purifier_ports::loader::enter();
        }
        let mut snap = decision.snapshot;
        if ports.deadline_missed() {
            snap.latched = true;
            if let Some(motor) = snap.motor.as_mut() {
                motor.target_rpm = 0;
            }
        }
        let settings = app.ctl.settings();
        note::step(note::HOST);
        if let Some(frame) = app.link.poll_tx(now, settings, snap, &mut tx) {
            ports.uart_write(frame);
        }
        note::step(note::STORAGE);
        store.tick(&mut ports, &mut app, ms()).await;
        note::step(note::CLIMATE);
        if now >= next_climate {
            next_climate = now.saturating_add(1000);
            let reading = climate(&mut ports).await;
            if let Some(r) = reading {
                app.climate(ms(), r);
            }
            if let Some(compensate) = gas_feature {
                app.link.product.gas =
                    gas_read(&mut ports, &mut gas_state, reading.filter(|_| compensate)).await;
                if app.link.product.gas.is_some() {
                    store.note_gas(&gas_state);
                }
            }
        }
        note::step(note::DISPLAY);
        if now >= next_frame {
            let mut status = panel.status_from_link(now, &mut app.link, settings, &snap);
            if app.link.product.fahrenheit {
                status.temp_unit = panel_service::TempUnit::Fahrenheit;
                status.temp = snap.temp.map(|v| status.temp_unit.from_tenths_c(v));
            }
            let _ = panel.tick(now, &status, &mut ports.oled).await;
            if panel.take_chirp() {
                ports.tone(purifier_profiles::tone::Tone::Key.notes(app_purifier::voice(MODEL)));
            }
            next_frame = ms().saturating_add(50);
        }
        note::step(note::IDLE);
        Timer::after_millis(5).await;
    }
}
