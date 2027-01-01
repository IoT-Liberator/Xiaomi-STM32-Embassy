//! An I2C bus that several tasks share. A client has it for one transfer, or for the transfers
//! that form one sensor step, and then lets the others run. A transfer blocks for 5 ms at most,
//! waiting for a busy bus and recovery apart. The motor task preempts it.
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, mutex::Mutex};
use purifier_sensors::bus::BlockingBus;

pub type SharedBus = Mutex<NoopRawMutex, BlockingBus<purifier_boards::Bus>>;

/// Give a bus a place for the life of the firmware. `$bus` once for each place in the source.
macro_rules! share {
    ($bus:expr) => {
        &*cortex_m::singleton!(: $crate::runtime::shared_bus::SharedBus =
            embassy_sync::mutex::Mutex::new(purifier_sensors::bus::BlockingBus($bus)))
        .expect("a bus is shared once")
    };
}
pub(crate) use share;

/// The HAL owns at most two physical controllers. Their positions do not
/// identify a device; every client is bound by the controller number.
pub(crate) fn controller(
    buses: &[Option<(u8, &'static SharedBus)>; 2],
    instance: u8,
) -> &'static SharedBus {
    buses
        .iter()
        .flatten()
        .find_map(|&(number, bus)| (number == instance).then_some(bus))
        .expect("declared I2C controller unavailable at runtime")
}
