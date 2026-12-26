use crate::{health, motor, note, storage};
use embassy_executor::Spawner;
use embassy_time::{Instant, Timer};
use embedded_hal_async::i2c::I2c;
use link_service::{FwVersion, Identity, LINE_OUT};
use product_inputs::{Model, gas};
use purifier::{Appliance, product};
use purifier_boards::Ports;
use purifier_ui::panel::{Controls, Effect, Host, ProductPanel};

#[cfg(feature = "meb1")]
pub const MODEL: Model = Model::Meb1;
#[cfg(feature = "meb1")]
use purifier_ui::panel::art::ELITE as ART;
#[cfg(feature = "mb5")]
pub const MODEL: Model = Model::Mb5;
#[cfg(feature = "mb5")]
use purifier_ui::panel::art::FOUR as ART;
#[cfg(feature = "vb4")]
pub const MODEL: Model = Model::Vb4;
#[cfg(feature = "vb4")]
use purifier_ui::panel::art::FOUR_PRO as ART;
#[cfg(feature = "za1")]
pub const MODEL: Model = Model::Za1;
#[cfg(feature = "za1")]
use purifier_ui::panel::art::SMARTMI as ART;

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

#[cortex_m_rt::exception]
unsafe fn DefaultHandler(_irq: i16) {
    stop(note::FAULT)
}

/// Resets or stays stopped, see `purifier_boards::start`.
fn stop(why: u8) -> ! {
    purifier_boards::start::fault(why)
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

pub async fn start(spawner: Spawner) {
    let mut ports = purifier_boards::init();
    let executor = purifier_boards::start_motor_executor();
    executor.spawn(motor::supervise(ports.take_motor()).expect("motor task"));
    purifier_boards::start::unmask();
    health::step();
    let cause = purifier_boards::take_reset_cause();
    let mut app = Appliance::new(
        MODEL,
        Identity {
            fw: FwVersion::running(None),
            image: Some(purifier_boards::program(MODEL)),
            uid: Some(purifier_boards::unique_id()),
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
    spawner.spawn(display(ports.take_oled()).expect("display task"));
    if let Some(cmd) = product_inputs::climate_start(MODEL) {
        let _ = ports.climate().write(0x44, &cmd).await;
    }
    let gas_feature = if MODEL == Model::Za1 {
        init_gas(&mut ports).await
    } else {
        None
    };
    spawner.spawn(particle_rx(ports.take_particle_rx()).expect("particle receiver"));
    let mut store = storage::Storage::new();
    health::step();
    store.load(&mut ports, &mut app).await;
    health::step();
    spawner.spawn(health::healthy_task().expect("health task"));
    let mut gas_state = store.gas();
    let mut tx = [0; LINE_OUT];
    let mut next_climate = 0;
    let mut next_frame = 0;

    loop {
        let now = ms();
        if app.link.host_acknowledged() {
            health::note_host_answer();
        }
        note::step(note::INPUT);
        // Drain a bounded chunk from each RX ring even on a permanently busy link.
        for _ in 0..128 {
            let Some(b) = ports.uart_read() else { break };
            app.receive(now, &[b]);
        }
        for _ in 0..64 {
            let Ok((at, byte)) = PARTICLES.try_receive() else {
                break;
            };
            app.particle_byte(at, byte);
        }
        read_panel(
            &mut ports,
            &mut app,
            &mut panel,
            &mut keys,
            &mut touch,
            &mut gestures,
            now,
        )
        .await;
        note::step(note::CONTROL);
        let decision = app.control(now, motor::contacts(), motor::feedback());
        motor::request(&decision);
        ports.sensor(decision.outputs.sensor);
        ports.lights(decision.outputs.lights);
        #[cfg(any(feature = "mb5", feature = "vb4"))]
        if let Some(bytes) = decision.outputs.ask {
            ports.pm_write(&bytes);
        }
        if let Some(tone) = decision.outputs.tone {
            ports.tone(tone.notes(purifier::voice(MODEL)));
        }
        #[cfg(feature = "meb1")]
        if app.link.update_hold() {
            motor::stop_for_update().await;
            purifier_boards::receive::take_file();
        }
        #[cfg(not(feature = "meb1"))]
        if app.link.handover_due(now) {
            purifier_boards::loader::enter();
        }
        let snap = decision.snapshot;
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
        embassy_futures::select::select(crate::status::changed(), Timer::after_millis(5)).await;
    }
}

use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use purifier_ui::panel::{PanelOutput, PanelUpdate};
static DISPLAY: Signal<CriticalSectionRawMutex, PanelUpdate> = Signal::new();

#[embassy_executor::task]
async fn display(mut oled: purifier_boards::Oled) {
    let mut output = PanelOutput::new();
    loop {
        let update = DISPLAY.wait().await;
        let _ = output.tick(ms(), update, &mut oled).await;
    }
}

// Timestamp bytes on reception so a busy EEPROM or climate bus cannot
// extend the freshness of a completed frame.
static PARTICLES: embassy_sync::channel::Channel<CriticalSectionRawMutex, (u64, u8), 128> =
    embassy_sync::channel::Channel::new();

#[embassy_executor::task]
async fn particle_rx(mut rx: embassy_stm32::usart::BufferedUartRx<'static>) {
    use embedded_io_async::Read;
    let mut buffer = [0; 32];
    loop {
        match rx.read(&mut buffer).await {
            Ok(0) | Err(_) => Timer::after_millis(5).await,
            Ok(count) => {
                let at = ms();
                for &byte in &buffer[..count] {
                    PARTICLES.send((at, byte)).await;
                }
            }
        }
    }
}

async fn read_panel(
    ports: &mut Ports,
    app: &mut Appliance,
    panel: &mut ProductPanel,
    keys: &mut Controls,
    touch: &mut product_inputs::EliteTouch,
    gestures: &mut product_inputs::Gestures,
    now: u64,
) {
    let enabled = app.link.product.gestures && !app.link.update_hold();
    if !enabled {
        *gestures = product_inputs::Gestures::new();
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
        keys.set_fault(motor::can_restart());
        match sample_keys(ports, touch).await {
            None => keys.unknown(now),
            Some(mask) => {
                keys.set_host(if app.link.extended() {
                    Host::Extended
                } else if app.link.plain_host(now) {
                    Host::Original
                } else {
                    Host::Unknown
                });
                let was_on = app.ctl.settings().power;
                if let Some(effect) = keys.sample(now, mask, &mut app.ctl) {
                    if effect == Effect::RestartFan || (!was_on && app.ctl.settings().power) {
                        motor::request_fault_clear();
                    }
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
}
