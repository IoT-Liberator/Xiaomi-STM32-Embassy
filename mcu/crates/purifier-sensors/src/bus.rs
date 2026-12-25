//! One physical I²C owner per executor. Each client borrows it for a transaction.
//! Use an explicit lock across transfers that form one indivisible sensor step.
/// Each call blocks thread mode for at most the bus timeout and then yields, so the two
/// transfers of one fetch never hold the other thread-mode tasks for more than one timeout at
/// a time. The supervisor runs on the interrupt executor and is not affected.
pub struct BlockingBus<B>(pub B);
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

/// A handle on a shared bus. Each transaction takes the bus for itself, so other clients come
/// in between, for example the climate sensor between the chunks of an EEPROM read-out.
pub struct Shared<'a, B>(
    pub &'a embassy_sync::mutex::Mutex<embassy_sync::blocking_mutex::raw::NoopRawMutex, B>,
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
        let result = {
            let mut bus = self.0.lock().await;
            bus.transaction(address, operations).await
        };
        // A ready client polled first in join3 must not take the lock again
        // before waiting clients can run. Yield after releasing the guard.
        embassy_futures::yield_now().await;
        result
    }
}
