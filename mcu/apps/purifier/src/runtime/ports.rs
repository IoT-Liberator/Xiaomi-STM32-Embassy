//! Allocate each physical port once. The control task handles the radio and
//! consumes snapshots from independent workers. Only the motor interrupt can
//! drive the fan. 3H must select its vectors before unmasking interrupts.
use super::{control, shared_bus};
use crate::{health, sensors::climate, storage};
use embassy_executor::Spawner;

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
    crate::motor::start(ports.take_motor());
    #[cfg(not(hardware = "mb3"))]
    let cause = {
        purifier_boards::retained_state::unmask();
        purifier_boards::take_reset_cause()
    };
    health::step();
    let uart = ports.take_host();
    let rx = ports.take_particle_rx();
    let tx = ports.take_particle_tx();
    let reset = ports.take_reader_reset();
    let bus = shared_bus::share!(ports.take_storage());
    #[cfg(any(hardware = "meb1", hardware = "za1"))]
    let climate_bus = shared_bus::share!(ports.take_climate());
    #[cfg(not(any(hardware = "meb1", hardware = "za1")))]
    let climate_bus = bus;

    let mut app = purifier::Appliance::stopped(
        crate::MODEL,
        super::identity(cause),
        embassy_time::Instant::now().as_millis(),
    );
    app.enable_services();
    app.link_mut().set_reboot_cause(cause);
    app.link_mut().model_state.reset_cause = cause;
    defmt::info!(
        "purifier hello: v{} miio ext {}",
        env!("CARGO_PKG_VERSION"),
        link_service::EXTENSION_VERSION
    );
    spawner.spawn(crate::sensors::particles::uart(rx, tx).expect("particle UART"));

    health::step();
    let mut store = storage::Settings::start(spawner, bus, &mut app).await;
    let mut panel = crate::ui::panel::Panel::start(spawner, &mut ports, climate_bus);
    spawner.spawn(crate::ui::buzzer::play(ports.take_speaker()).expect("buzzer"));
    spawner.spawn(health::healthy_task().expect("health"));
    spawner.spawn(storage::tag_task::reader(bus, reset).expect("tag reader"));
    spawner.spawn(
        climate::climate_task(
            climate_bus,
            #[cfg(hardware = "za1")]
            crate::sensors::gas::GasSensor::new(store.gas()),
            #[cfg(hardware = "meb1")]
            crate::sensors::gas::GasSensor::new(product_inputs::Gas::new()),
        )
        .expect("climate"),
    );
    #[cfg(hardware = "mb3")]
    {
        // SAFETY: all task handles, interrupt priorities and the motor gate are ready.
        unsafe { purifier_boards::critical::unmask() };
    }
    // Continue in the Embassy main task. Borrow the restored application
    // and panel in place so spawning cannot copy either through the stack.
    control::run(uart, &mut app, ports, &mut store, &mut panel).await;
}
