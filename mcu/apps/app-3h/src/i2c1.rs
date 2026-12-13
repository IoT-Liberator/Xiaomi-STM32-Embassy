//! I2C1 has one owner task. EEPROM read-out, T/RH polling and the filter tag reader run
//! concurrently, one chunk, sensor step or register access at a time, so the sensor stale limit
//! does not depend on the EEPROM or the tag.
//! Each transfer blocks thread mode for at most the bus timeout and then yields.
use embassy_stm32::{
    i2c::{I2c, Master},
    mode::Blocking,
};

/// Each call blocks thread mode for at most the bus timeout and then yields, so the two
/// transfers of one fetch never hold the other thread-mode tasks for more than one timeout at
/// a time. The supervisor runs on the interrupt executor and is not affected. Replace this
/// with the DMA driver on hardware.
struct BlockingBus<B>(B);
impl<B: embedded_hal::i2c::I2c> embedded_hal_async::i2c::ErrorType for BlockingBus<B> {
    type Error = B::Error;
}
impl<B: embedded_hal::i2c::I2c> embedded_hal_async::i2c::I2c for BlockingBus<B> {
    async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [embedded_hal::i2c::Operation<'_>],
    ) -> Result<(), Self::Error> {
        let result = self.0.transaction(address, operations);
        embassy_futures::yield_now().await;
        result
    }
}

/// The EEPROM's handle on the shared bus: each transaction (address bytes and read in one)
/// takes the bus for itself, so the T/RH steps come in between the chunks of a read-out.
struct Shared<'a, B>(
    &'a embassy_sync::mutex::Mutex<embassy_sync::blocking_mutex::raw::NoopRawMutex, B>,
);
impl<B: embedded_hal_async::i2c::I2c> embedded_hal_async::i2c::ErrorType for Shared<'_, B> {
    type Error = B::Error;
}
impl<B: embedded_hal_async::i2c::I2c> embedded_hal_async::i2c::I2c for Shared<'_, B> {
    async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [embedded_hal::i2c::Operation<'_>],
    ) -> Result<(), Self::Error> {
        let mut bus = self.0.lock().await;
        bus.transaction(address, operations).await
    }
}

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
