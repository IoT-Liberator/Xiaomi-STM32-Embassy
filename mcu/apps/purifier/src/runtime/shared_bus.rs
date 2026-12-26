//! I2C1 has one owner task. EEPROM read-out, T/RH polling and the filter tag reader run
//! concurrently, one chunk, sensor step or register access at a time, so the sensor stale limit
//! does not depend on the EEPROM or the tag.
//! The transfer timeout excludes waiting for BUSY and bus recovery. The task yields between transfers.
use purifier_sensors::bus::{BlockingBus, Shared};

/// Load the EEPROM while polling the sensor on the same bus.
#[embassy_executor::task]
pub async fn i2c1_task(
    i2c: purifier_boards::Bus,
    image: &'static mut [u8; purifier_storage::layout::mb3::SIZE],
    rfid_reset: embassy_stm32::gpio::Output<'static>,
) {
    let bus = embassy_sync::mutex::Mutex::<embassy_sync::blocking_mutex::raw::NoopRawMutex, _>::new(
        BlockingBus(i2c),
    );
    let mut nv_bus = Shared(&bus);
    let rfid = crate::storage::tag_task::poll(Shared(&bus), rfid_reset);
    embassy_futures::join::join3(
        crate::storage::eeprom::run(&mut nv_bus, image),
        crate::sensors::climate::poll(&bus),
        rfid,
    )
    .await;
}
