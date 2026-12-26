//! An I2C bus that several tasks share. A client has it for one transfer, or for the transfers
//! that form one sensor step, and then lets the others run. A transfer blocks for 5 ms at most,
//! waiting for a busy bus and recovery apart. The motor task preempts it.
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, mutex::Mutex};
use purifier_sensors::bus::BlockingBus;
#[cfg(hardware = "mb3")]
use purifier_sensors::bus::Shared;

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

/// EEPROM and tag reader of the 3H. They take turns with the climate task, one chunk or
/// register access at a time, so its readings do not go stale during the read-out.
#[cfg(hardware = "mb3")]
#[embassy_executor::task]
pub async fn storage_task(
    bus: &'static SharedBus,
    image: &'static mut [u8; purifier_storage::layout::mb3::SIZE],
    rfid_reset: embassy_stm32::gpio::Output<'static>,
) {
    let mut nv_bus = Shared(bus);
    embassy_futures::join::join(
        crate::storage::eeprom::run(&mut nv_bus, image),
        crate::storage::tag_task::poll(Shared(bus), rfid_reset),
    )
    .await;
}
