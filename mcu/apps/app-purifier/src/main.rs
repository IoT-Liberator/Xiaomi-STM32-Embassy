//! Application of the four nominal-RPM boards. It writes no flash and has no way
//! into a loader, except on the 4 Pro.
#![no_std]
#![no_main]

mod health;
#[cfg(any(feature = "f412", feature = "uni"))]
mod mb3;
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

/// The board that runs. The start has found it.
fn model() -> Model {
    use purifier_ports::Kind;
    match purifier_ports::kind() {
        Kind::Mb5 => Model::Mb5,
        Kind::Vb4 => Model::Vb4,
        Kind::Za1 => Model::Za1,
        Kind::Meb1 => Model::Meb1,
        Kind::Mb5a => Model::Mb5a,
        Kind::Mb3 => Model::Mb3,
    }
}

/// Only the pictures of boards that this program can run on.
fn art(model: Model) -> &'static panel_service::art::Art {
    use panel_service::art;
    match model {
        #[cfg(any(feature = "f412", feature = "uni"))]
        Model::Meb1 => &art::ELITE,
        #[cfg(any(feature = "gd32", feature = "uni"))]
        Model::Vb4 => &art::FOUR_PRO,
        #[cfg(any(feature = "gd32", feature = "uni"))]
        Model::Za1 => &art::SMARTMI,
        _ => &art::FOUR,
    }
}

const fn target(model: Model) -> slot_image::product::Target {
    match model {
        Model::Meb1 => slot_image::product::Target::Meb1,
        Model::Mb5 => slot_image::product::Target::Mb5,
        Model::Mb5a => slot_image::product::Target::Mb5a,
        Model::Mb3 => slot_image::product::Target::Mb3,
        Model::Vb4 => slot_image::product::Target::Vb4,
        Model::Za1 => slot_image::product::Target::Za1,
    }
}

// Kept by build.rs for xtask. The 4 and 4 Pro envelopes alone cannot tell
// whether a binary was linked for the correct set of peripherals.
#[unsafe(no_mangle)]
static PURIFIER_MODEL: [u8; env!("PRODUCT").len()] =
    *env!("PRODUCT").as_bytes().as_array().unwrap();

/// Marks an image that can be replaced without SWD, in the ELF and in the packed file:
/// it hands over to the original loader, on Elite after it has taken the file itself.
#[unsafe(no_mangle)]
static PURIFIER_HANDS_OVER: [u8; HANDS_OVER.len()] = *HANDS_OVER.as_bytes().as_array().unwrap();
const HANDS_OVER: &str = concat!(env!("PRODUCT"), " stock-loader");

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    stop(note::PANIC)
}

// The stack may be what is exhausted: it starts anew before anything is pushed.
core::arch::global_asm!(
    ".section .HardFault.user,\"ax\",%progbits",
    ".global HardFault",
    ".type HardFault,%function",
    ".thumb_func",
    "HardFault:",
    "ldr r0, =_stack_start",
    "msr msp, r0",
    "ldr r0, ={fault}",
    "bx r0",
    ".ltorg",
    fault = sym hard_fault,
);

extern "C" fn hard_fault() -> ! {
    stop(note::FAULT)
}

#[cortex_m_rt::exception]
unsafe fn DefaultHandler(_irq: i16) {
    stop(note::FAULT)
}

/// Resets or stays stopped, see `purifier_ports::start`.
fn stop(why: u8) -> ! {
    purifier_ports::start::fault(why)
}

fn ms() -> u64 {
    Instant::now().as_millis()
}

async fn climate(ports: &mut Ports) -> Option<product_inputs::Reading> {
    let (cmd, delay) = product_inputs::climate_request(model());
    let mut buf = [0; 6];
    ports.climate().write(0x44, cmd).await.ok()?;
    if delay > 0 {
        Timer::after_millis(delay.into()).await;
    }
    ports.climate().read(0x44, &mut buf).await.ok()?;
    product_inputs::climate(model(), &buf).ok()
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
    if model() != Model::Meb1 {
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

/// The version that the file was signed with, where its head has one, else the one that was
/// built.
fn version() -> FwVersion {
    #[cfg(any(feature = "f412", feature = "uni"))]
    if let Some((major, minor, patch, build)) = purifier_ports::signed_version() {
        return FwVersion {
            major,
            minor,
            patch,
            build,
        };
    }
    FwVersion {
        major: env!("CARGO_PKG_VERSION_MAJOR").parse().unwrap(),
        minor: env!("CARGO_PKG_VERSION_MINOR").parse().unwrap(),
        patch: env!("CARGO_PKG_VERSION_PATCH").parse().unwrap(),
        build: link_service::build(option_env!("FIRMWARE_BUILD")),
    }
}

/// What service 91 says about this controller.
fn identity(cause: u8) -> Identity {
    Identity {
        fw: version(),
        image: Some(purifier_ports::program(target(model()))),
        uid: Some(purifier_ports::unique_id()),
        last_stop: Some(link_service::LastStop {
            cause,
            note: note::last(),
        }),
    }
}

#[cfg(feature = "uni")]
#[embassy_executor::task]
async fn three(ports: Ports, identity: Identity, cause: u8) {
    mb3::run(ports, identity, cause).await
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let mut ports = purifier_ports::init();
    purifier_ports::start::unmask();
    health::step();
    let cause = purifier_ports::take_reset_cause();
    #[cfg(any(feature = "f412", feature = "uni"))]
    if model() == Model::Mb3 {
        #[cfg(feature = "uni")]
        {
            // Its memory is where the GD32s have none.
            unsafe extern "C" {
                static mut __sbig: u32;
                static mut __ebig: u32;
            }
            // SAFETY: nothing has used it yet, and this chip has it.
            unsafe {
                let (mut at, end) = (&raw mut __sbig, &raw mut __ebig);
                while at < end {
                    at.write_volatile(0);
                    at = at.add(1);
                }
            }
            spawner.spawn(three(ports, identity(cause), cause).unwrap());
            return;
        }
        #[cfg(not(feature = "uni"))]
        mb3::run(ports, identity(cause), cause).await
    }
    let mut app = Appliance::new(model(), identity(cause), ms());
    app.link.product.reset_cause = cause;
    let mut keys = Controls::new(product(model()));
    let mut touch = product_inputs::EliteTouch::new();
    let mut gestures = product_inputs::Gestures::new();
    let mut panel = ProductPanel::new(product(model()), art(model()));
    ports.oled_reset(true);
    Timer::after_millis(10).await;
    ports.oled_reset(false);
    Timer::after_millis(20).await;
    panel.ui().boot(ms());
    if let Some(cmd) = product_inputs::climate_start(model()) {
        let _ = ports.climate().write(0x44, &cmd).await;
    }
    let gas_feature = if model() == Model::Za1 {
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
        health.pass(now, app.link.host_acknowledged());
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
                app.toggle_plasma();
            }
        }
        note::step(note::CONTROL);
        let decision = app.step(now, ports.interlocks(), ports.pulses());
        ports.drive(decision.speed);
        ports.sensor(decision.outputs.sensor);
        ports.lights(decision.outputs.lights);
        if model() == Model::Meb1 {
            ports.motor(decision.outputs.rail, decision.outputs.release);
        } else {
            ports.rail(decision.outputs.rail);
        }
        if let Some(bytes) = decision.outputs.ask {
            ports.pm_write(&bytes);
        }
        ports.charge(decision.outputs.ionizer, decision.outputs.uv);
        if let Some(tone) = decision.outputs.tone {
            ports.tone(tone.notes(app_purifier::voice(model())));
        }
        // The Elite takes the file itself. Its motor has lost its supply by now.
        #[cfg(any(feature = "f412", feature = "uni"))]
        if model() == Model::Meb1 && app.link.update_hold() {
            purifier_ports::receive::take_file();
        }
        if model() != Model::Meb1 && app.link.handover_due(now) {
            purifier_ports::loader::enter();
        }
        let snap = decision.snapshot;
        let settings = app.ctl.settings();
        note::step(note::HOST);
        if let Some(frame) = app.link.poll_tx(now, settings, snap, &mut tx) {
            ports.uart_write(frame);
        }
        ports.step_done();
        note::step(note::STORAGE);
        store.tick(&mut ports, &mut app, ms()).await;
        ports.step_done();
        note::step(note::CLIMATE);
        if now >= next_climate {
            next_climate = now.saturating_add(1000);
            let reading = climate(&mut ports).await;
            if let Some(r) = reading {
                app.climate(ms(), r);
            }
            if let Some(compensate) = gas_feature {
                ports.step_done();
                app.link.product.gas =
                    gas_read(&mut ports, &mut gas_state, reading.filter(|_| compensate)).await;
                if app.link.product.gas.is_some() {
                    store.note_gas(&gas_state);
                }
            }
        }
        ports.step_done();
        note::step(note::DISPLAY);
        if now >= next_frame {
            let mut status = panel.status_from_link(now, &mut app.link, settings, &snap);
            if app.link.product.fahrenheit {
                status.temp_unit = panel_service::TempUnit::Fahrenheit;
                status.temp = snap.temp.map(|v| status.temp_unit.from_tenths_c(v));
            }
            let _ = panel.tick(now, &status, ports.oled()).await;
            if panel.take_chirp() {
                ports.tone(purifier_profiles::tone::Tone::Key.notes(app_purifier::voice(model())));
            }
            next_frame = ms().saturating_add(50);
        }
        ports.step_done();
        note::step(note::IDLE);
        Timer::after_millis(5).await;
    }
}
