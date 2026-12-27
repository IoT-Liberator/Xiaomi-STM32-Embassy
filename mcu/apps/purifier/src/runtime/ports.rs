//! Allocate each physical port once. The control task handles the radio and
//! consumes snapshots from independent workers. Only the motor interrupt can
//! drive the fan. 3H must select its vectors before unmasking interrupts.
use super::{control, shared_bus};
use crate::{health, sensors::climate, storage};
use embassy_executor::Spawner;
#[cfg(hardware = "mb3")]
use embassy_time::Duration;
use embassy_time::Timer;

#[cfg(not(hardware = "mb3"))]
mod markers {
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
}

pub(crate) async fn start(spawner: Spawner) {
    #[cfg(hardware = "mb3")]
    let cause = {
        // SAFETY: slot_entry masks interrupts before RAM and peripheral setup.
        unsafe { purifier_boards::handoff::select_runtime_vectors() };
        purifier_boards::debug_halt::freeze_supervisor_timers_on_halt();
        purifier_boards::take_reset_cause()
    };
    let mut ports = purifier_boards::init();
    let motor = ports.take_motor();
    #[cfg(not(hardware = "mb3"))]
    let cause = {
        crate::motor::start(motor);
        purifier_boards::retained_state::unmask();
        purifier_boards::take_reset_cause()
    };
    health::step();
    let uart = ports.take_host();
    let rx = ports.take_particle_rx();
    let reset = ports.take_reader_reset();
    let bus = shared_bus::share!(ports.take_storage());
    #[cfg(any(hardware = "meb1", hardware = "za1"))]
    let climate_bus = shared_bus::share!(ports.take_climate());
    #[cfg(not(any(hardware = "meb1", hardware = "za1")))]
    let climate_bus = bus;

    let mut app = purifier::Appliance::new(
        crate::MODEL,
        super::identity(cause),
        embassy_time::Instant::now().as_millis(),
    );
    app.link_mut().set_reboot_cause(cause);
    app.link_mut().model_state.reset_cause = cause;

    #[cfg(hardware = "mb3")]
    let nv_image = {
        use crate::{
            sensors::particles,
            storage::filter,
            ui::{button, buzzer, indicators, panel, touch},
        };
        use purifier_storage::layout::mb3::SIZE;
        let oled = ports.take_oled();
        defmt::info!(
            "purifier hello: v{} miio ext {}",
            env!("CARGO_PKG_VERSION"),
            link_service::EXTENSION_VERSION
        );
        spawner.spawn(heartbeat().expect("heartbeat"));
        spawner.spawn(
            particles::pm_task(rx, ports.pm_tx.into_task(), ports.sensor.into_task())
                .expect("spawn PM task"),
        );
        spawner.spawn(buzzer::beep_task(ports.buzzer).expect("spawn beep task"));
        spawner.spawn(indicators::aqi_led_task(ports.aqi_leds).expect("spawn AQI LED task"));
        spawner
            .spawn(panel::panel_task(oled, ports.oled_rst.into_task()).expect("spawn panel task"));
        spawner.spawn(button::button_task(ports.button).expect("spawn button task"));
        spawner
            .spawn(touch::touch_task(ports.touch_i2c, ports.touch_irq).expect("spawn touch task"));
        spawner.spawn(filter::filter_task().expect("spawn filter task"));

        cortex_m::singleton!(: [u8; SIZE] = [0xFF; SIZE]).expect("EEPROM image buffer taken once")
    };
    #[cfg(not(hardware = "mb3"))]
    let (mut store, mut panel) = {
        use crate::{
            sensors::particles,
            ui::{display, keys},
        };
        ports.oled_reset(true);
        Timer::after_millis(10).await;
        ports.oled_reset(false);
        Timer::after_millis(20).await;
        let panel = display::panel();
        spawner.spawn(display::display(ports.take_oled()).expect("display"));
        spawner.spawn(particles::particle_rx(rx).expect("particle receiver"));
        let mut store = storage::PrefixSettings::new(bus);
        health::step();
        store.load(&mut app).await;
        spawner.spawn(keys::sample(ports.take_keys(), climate_bus).expect("key sampler"));
        (store, panel)
    };
    health::step();
    spawner.spawn(health::healthy_task().expect("health"));
    spawner.spawn(
        storage::eeprom::writer(
            bus,
            #[cfg(hardware = "mb3")]
            nv_image,
        )
        .expect("settings writer"),
    );
    spawner.spawn(storage::tag_task::reader(bus, reset).expect("tag reader"));
    spawner.spawn(
        climate::climate_task(
            climate_bus,
            #[cfg(hardware = "za1")]
            crate::sensors::gas::GasSensor::new(store.gas()),
        )
        .expect("climate"),
    );
    #[cfg(hardware = "mb3")]
    {
        crate::motor::start(motor);
        // SAFETY: all task handles, interrupt priorities and the motor gate are ready.
        unsafe { purifier_boards::critical::unmask() };
    }
    // Continue in the Embassy main task. Borrow the restored application
    // and panel in place so spawning cannot copy either through the stack.
    control::run(
        uart,
        &mut app,
        #[cfg(not(hardware = "mb3"))]
        ports,
        #[cfg(not(hardware = "mb3"))]
        &mut store,
        #[cfg(not(hardware = "mb3"))]
        &mut panel,
    )
    .await;
}

#[cfg(hardware = "mb3")]
#[embassy_executor::task]
async fn heartbeat() {
    let mut n = 0u32;
    loop {
        Timer::after(Duration::from_millis(500)).await;
        n = n.wrapping_add(1);
        defmt::info!("heartbeat {}", n);
    }
}
