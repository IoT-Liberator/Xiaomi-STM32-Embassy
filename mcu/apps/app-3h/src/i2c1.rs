//! I2C1 has one owner task. EEPROM read-out, T/RH polling and the filter tag reader run
//! concurrently, one chunk, sensor step or register access at a time, so the sensor stale limit
//! does not depend on the EEPROM or the tag.
//! Each transfer blocks thread mode for at most the bus timeout and then yields.
use embassy_stm32::{
    i2c::{I2c, Master},
    mode::Blocking,
};

use purifier_sensors::bus::{BlockingBus, Shared};

/// Load the EEPROM while polling the sensor on the same bus.
#[embassy_executor::task]
pub async fn i2c1_task(
    i2c: I2c<'static, Blocking, Master>,
    image: &'static mut [u8; eeprom_3h::SIZE],
    rfid_reset: embassy_stm32::gpio::Output<'static>,
) {
    let bus = embassy_sync::mutex::Mutex::<embassy_sync::blocking_mutex::raw::NoopRawMutex, _>::new(
        BlockingBus(i2c),
    );
    let mut nv_bus = Shared(&bus);
    let rfid = crate::rfid::poll(Shared(&bus), rfid_reset);
    if cfg!(feature = "mutant-nv-blocks-th") {
        // Simulation mutant: the sensor waits for the whole read-out.
        crate::nv::load(&mut nv_bus, image).await;
        embassy_futures::join::join(crate::th::poll(&bus), rfid).await;
    } else {
        embassy_futures::join::join3(
            crate::nv::run(&mut nv_bus, image),
            crate::th::poll(&bus),
            rfid,
        )
        .await;
    }
}
