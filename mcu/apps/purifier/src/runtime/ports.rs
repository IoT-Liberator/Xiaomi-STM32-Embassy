//! Allocate each physical port once. The control task handles the radio and
//! consumes snapshots from independent workers. Only the motor interrupt can
//! drive the fan. Board boot code selects the runtime vectors before driver setup.
use super::{control, shared_bus};
use crate::{health, storage};
use embassy_executor::Spawner;
use purifier_profiles::{
    catalogue::{Controls, Inputs},
    devices::{CKS05T, EEPROM, TOUCH},
};

pub(crate) async fn start(spawner: Spawner) {
    // SAFETY: pre-init left interrupts masked. RAM is ready and no driver exists.
    let cause = unsafe { purifier_boards::prepare_runtime() };
    let mut ports = purifier_boards::init();
    crate::motor::start(ports.take_motor());
    // SAFETY: the board has selected its runtime vectors and installed the
    // drivers, IRQ priorities and motor deadline handler. Storage can now await I/O.
    unsafe { purifier_boards::critical::unmask() };
    health::step();
    let uart = ports.take_host();
    let rx = ports.take_particle_rx();
    let tx = ports.take_particle_tx();
    let [first, second] = ports.take_i2c();
    let buses = [
        first.map(|(instance, bus)| (instance, shared_bus::share!(bus))),
        second.map(|(instance, bus)| (instance, shared_bus::share!(bus))),
    ];
    // Resolve addresses and bus ownership at build time. Keep only the
    // selected controller numbers in the task, never the full schematic.
    const BOARD: &purifier_profiles::Board = crate::MODEL.product().board;
    let controller = |instance| shared_bus::controller(&buses, instance);
    let storage_bus = controller(const { BOARD.i2c_route(EEPROM).expect("EEPROM").instance });
    let touch_bus = const {
        match crate::MODEL.product().inputs {
            Inputs::Panel(Controls::TouchAndRear) => BOARD.i2c_route(TOUCH),
            Inputs::Panel(Controls::FourKeys) => BOARD.i2c_route(CKS05T),
            _ => None,
        }
    }
    .map(|route| controller(route.instance));
    #[cfg(climate_sensor = "sht3x")]
    let climate_bus = controller(
        const {
            BOARD
                .i2c_route(purifier_profiles::devices::SHT3X)
                .expect("SHT3x")
                .instance
        },
    );
    #[cfg(climate_sensor = "sht4x")]
    let climate_bus = controller(
        const {
            BOARD
                .i2c_route(purifier_profiles::devices::SHT4X)
                .expect("SHT4x")
                .instance
        },
    );
    #[cfg(sgp30)]
    let gas_bus = controller(
        const {
            match BOARD.i2c_route(purifier_profiles::devices::SGP30) {
                Some(route) => route.instance,
                None => {
                    BOARD
                        .i2c_route(purifier_profiles::devices::GAS_PROBE)
                        .expect("gas probe")
                        .instance
                }
            }
        },
    );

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
    let mut store = storage::Settings::start(spawner, storage_bus, &mut app).await;
    let mut panel = crate::ui::panel::Panel::start(spawner, &mut ports, touch_bus);
    spawner.spawn(health::healthy_task().expect("health"));
    if let Some(reader) = const { crate::MODEL.product().board.rfid_reader() } {
        let bus = shared_bus::controller(&buses, reader.route.instance);
        let reset = ports.take_reader_reset().expect("routed RFID reset");
        spawner.spawn(storage::tag_task::reader(bus, reset).expect("tag reader"));
    }
    #[cfg(any(climate_sensor = "sht3x", climate_sensor = "sht4x"))]
    spawner.spawn(
        crate::sensors::climate::climate_task(
            climate_bus,
            #[cfg(sgp30)]
            (gas_bus, crate::sensors::gas::GasSensor::new(store.gas())),
        )
        .expect("climate"),
    );
    // Continue in the Embassy main task. Borrow the restored application
    // and panel in place so spawning cannot copy either through the stack.
    control::run(uart, &mut app, ports, &mut store, &mut panel).await;
}
