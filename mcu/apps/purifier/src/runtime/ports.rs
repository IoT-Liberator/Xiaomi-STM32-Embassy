//! One entry from main.rs for all purifiers. init.rs builds the Ports in
//! boards/purifier-boards/src/resources/mod.rs. Only the motor executor can
//! drive the fan. The thread executor handles the host, panel and sensors.
//!
//! The 3H loader needs vector selection before peripheral setup. Its EEPROM
//! read overlaps MIIO and climate samples (control.rs and shared_bus.rs).
//! The other boards restore a prefix before polling their devices in poll.rs.
use embassy_executor::Spawner;
#[cfg(hardware = "mb3")]
use embassy_time::{Duration, Timer};

pub(crate) async fn start(spawner: Spawner) {
    #[cfg(hardware = "mb3")]
    let cause = {
        // SAFETY: boot/slot_entry.rs masked interrupts before RAM setup.
        // No driver exists yet and interrupts stay masked through task setup.
        unsafe { purifier_boards::handoff::select_runtime_vectors() };
        purifier_boards::debug_halt::freeze_supervisor_timers_on_halt();
        purifier_boards::take_reset_cause()
    };
    let mut ports = purifier_boards::init();
    let motor = ports.take_motor();
    #[cfg(hardware = "mb3")]
    spawn_tasks(spawner, ports, cause);
    crate::motor::start(motor);

    #[cfg(hardware = "mb3")]
    // SAFETY: all drivers and priorities are ready and no critical section is active.
    unsafe {
        purifier_boards::critical::unmask()
    };
    #[cfg(not(hardware = "mb3"))]
    {
        purifier_boards::start::unmask();
        super::poll::run(spawner, ports).await;
    }
}

#[cfg(hardware = "mb3")]
fn spawn_tasks(spawner: Spawner, mut ports: purifier_boards::Ports, cause: u8) {
    use super::{control, shared_bus};
    use crate::{
        health,
        sensors::{climate, particles},
        storage::filter,
        ui::{button, buzzer, indicators, panel, touch},
    };
    use purifier_storage::layout::mb3::SIZE;
    let oled = ports.take_oled();
    let rx = ports.take_particle_rx();
    let reset = ports.take_reader_reset();
    let bus = shared_bus::share!(ports.take_storage());
    purifier_boards::watchdog::feed();
    let nv_image =
        cortex_m::singleton!(: [u8; SIZE] = [0xFF; SIZE]).expect("EEPROM image buffer taken once");
    defmt::info!(
        "purifier hello: v{} miio ext {}",
        env!("CARGO_PKG_VERSION"),
        link_service::EXTENSION_VERSION
    );
    spawner.spawn(health::healthy_task().expect("spawn healthy task"));
    spawner.spawn(heartbeat().expect("spawn heartbeat task"));
    spawner.spawn(
        control::control_link_task(ports.miio.into_task(), cause).expect("spawn control link task"),
    );
    spawner.spawn(
        particles::pm_task(rx, ports.pm_tx.into_task(), ports.sensor.into_task())
            .expect("spawn PM task"),
    );
    spawner.spawn(buzzer::beep_task(ports.buzzer).expect("spawn beep task"));
    spawner.spawn(indicators::aqi_led_task(ports.aqi_leds).expect("spawn AQI LED task"));
    spawner.spawn(panel::panel_task(oled, ports.oled_rst.into_task()).expect("spawn panel task"));
    spawner.spawn(button::button_task(ports.button).expect("spawn button task"));
    spawner.spawn(touch::touch_task(ports.touch_i2c, ports.touch_irq).expect("spawn touch task"));
    spawner.spawn(filter::filter_task().expect("spawn filter task"));
    spawner.spawn(crate::storage::eeprom::writer(bus, nv_image).expect("settings writer"));
    spawner.spawn(crate::storage::tag_task::reader(bus, reset).expect("tag reader"));
    spawner.spawn(climate::climate_task(bus).expect("spawn climate task"));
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
