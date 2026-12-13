//! Climate conversions on shared buses.
use crate::bus::Shared;
use drv_sht3x::{Error, Reading, Sht3x};
use drv_sht4x::Conversion;
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, mutex::Mutex};
use embedded_hal_async::{delay::DelayNs, i2c::I2c};

/// A successful reading is stamped when received, before any consumer wakes.
pub type Sample = (u64, Reading);

/// Count only the first bus failure until a valid reading arrives.
#[derive(Default)]
pub struct Climate {
    periodic: Sht3x,
    failing: bool,
}

/// A polling step either starts periodic operation, delivers a sample or reports an error.
#[derive(Debug, PartialEq, Eq)]
pub enum Step<E> {
    /// Periodic operation started.
    Started,
    /// Valid sample and its receive time.
    Sample(Sample),
    /// The boolean indicates a new outage, eligible for the persistent counter.
    Failure(Error<E>, bool),
}

impl Climate {
    fn observe<E>(
        &mut self,
        result: Result<Option<Reading>, Error<E>>,
        now: impl FnOnce() -> u64,
    ) -> Step<E> {
        match result {
            Ok(Some(reading)) => {
                self.failing = false;
                Step::Sample((now(), reading))
            }
            Ok(None) => Step::Started,
            Err(error) => {
                let new_outage = !self.failing && matches!(error, Error::Bus(_));
                self.failing |= new_outage;
                Step::Failure(error, new_outage)
            }
        }
    }

    /// SHT3x: keep the fetch and read together, even across a yield in the I²C adapter.
    pub async fn periodic<B: I2c>(
        &mut self,
        bus: &Mutex<NoopRawMutex, B>,
        now: impl FnOnce() -> u64,
    ) -> Step<B::Error> {
        let result = {
            let mut bus = bus.lock().await;
            self.periodic.step(&mut *bus).await
        };
        self.observe(result, now)
    }

    /// SHT4x: other devices can use the bus during the conversion.
    pub async fn single<B: I2c, D: DelayNs>(
        &mut self,
        bus: &Mutex<NoopRawMutex, B>,
        conversion: Conversion,
        delay: &mut D,
        now: impl FnOnce() -> u64,
    ) -> Step<B::Error> {
        let result = conversion.measure(&mut Shared(bus), delay).await.map(Some);
        self.observe(result, now)
    }
}
