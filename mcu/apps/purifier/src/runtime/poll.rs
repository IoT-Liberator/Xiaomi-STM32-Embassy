//! Elite, 4, 4 Pro and Smartmi. Restore settings before the first control pass.
//! The loop owns Ports and shares the I2C buses with the climate task. It passes sensor data
//! to `Appliance::control` (`lib.rs`) and publishes decisions to the interrupt-driven
//! supervisor (`motor/outputs.rs`).
//! See `runtime/update.rs` for Elite's file receiver and the other boards' loader marks.
use crate::MODEL;
use crate::{health, motor, note, storage};
use embassy_executor::Spawner;
use embassy_time::{Instant, Timer};
use link_service::LINE_OUT;
use purifier::{Appliance, product};
use purifier_boards::Ports;
use purifier_ui::panel::{Controls, ProductPanel};

#[cfg(hardware = "meb1")]
use purifier_ui::panel::art::ELITE as ART;
#[cfg(hardware = "mb5")]
use purifier_ui::panel::art::FOUR as ART;
#[cfg(hardware = "vb4")]
use purifier_ui::panel::art::FOUR_PRO as ART;
#[cfg(hardware = "za1")]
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

fn ms() -> u64 {
    Instant::now().as_millis()
}

use super::shared_bus::{SharedBus, share};
use crate::sensors::climate::{TH_READING, climate_task};
use crate::ui::keys::{read_panel, sample};

pub(super) async fn run(spawner: Spawner, mut ports: Ports) {
    health::step();
    let cause = purifier_boards::take_reset_cause();
    let mut app = Appliance::new(MODEL, crate::runtime::identity(cause), ms());
    app.link.model_state.reset_cause = cause;
    let mut keys = Controls::new(product(MODEL));
    let mut gestures = product_inputs::Gestures::new();
    let mut panel = ProductPanel::new(product(MODEL), &ART);
    ports.oled_reset(true);
    Timer::after_millis(10).await;
    ports.oled_reset(false);
    Timer::after_millis(20).await;
    panel.ui().boot(ms());
    spawner.spawn(display(ports.take_oled()).expect("display task"));
    spawner.spawn(particle_rx(ports.take_particle_rx()).expect("particle receiver"));
    let storage_bus: &'static SharedBus = share!(ports.take_storage());
    // On 4 and 4 Pro everything is on one bus.
    #[cfg(any(hardware = "meb1", hardware = "za1"))]
    let climate_bus: &'static SharedBus = share!(ports.take_climate());
    #[cfg(any(hardware = "mb5", hardware = "vb4"))]
    let climate_bus = storage_bus;
    let mut store = storage::Storage::new(storage_bus);
    health::step();
    store.load(&mut app).await;
    spawner.spawn(sample(ports.take_keys(), climate_bus).expect("key sampler"));
    spawner.spawn(storage::slots::writer(storage_bus).expect("settings writer"));
    spawner.spawn(
        storage::tag_task::reader(storage_bus, ports.take_reader_reset()).expect("tag reader"),
    );
    health::step();
    spawner.spawn(health::healthy_task().expect("health task"));
    spawner.spawn(
        climate_task(
            climate_bus,
            #[cfg(hardware = "za1")]
            crate::sensors::gas::GasSensor::new(store.gas()),
        )
        .expect("climate task"),
    );
    let mut tx = [0; LINE_OUT];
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
        if let Some((at, reading)) = TH_READING.try_take() {
            app.climate(at, reading);
        }
        #[cfg(hardware = "za1")]
        if let Some((tvoc, history)) = crate::sensors::gas::TVOC.try_take() {
            app.link.model_state.gas = tvoc;
            if tvoc.is_some() {
                store.note_gas(history);
            }
        }
        read_panel(&mut app, &mut panel, &mut keys, &mut gestures, now);
        let contacts = motor::contacts();
        storage::tag_task::update(&mut app, contacts != 0);
        note::step(note::CONTROL);
        let decision = app.control(now, contacts, motor::feedback());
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
        super::update::ports(&app.link, now).await;
        let snap = decision.snapshot;
        let settings = app.ctl.settings();
        note::step(note::HOST);
        if let Some(frame) = app.link.poll_tx(now, settings, snap, &mut tx) {
            ports.uart_write(frame);
        }
        note::step(note::STORAGE);
        store.observe(&app);
        note::step(note::DISPLAY);
        if now >= next_frame {
            let mut status = panel.status_from_link(now, &mut app.link, settings, &snap);
            if app.link.model_state.fahrenheit {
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
