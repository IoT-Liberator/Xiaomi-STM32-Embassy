//! The SHT3x on a shared bus.
use drv_sht3x::{Error, Reading, Sht3x};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, mutex::Mutex};
use embedded_hal_async::i2c::I2c;

/// A successful reading is stamped when received, before any consumer wakes.
pub type Sample = (u64, Reading);

/// The sensor and whether its bus fails.
#[derive(Default)]
pub struct Climate {
    periodic: Sht3x,
    /// Set by the first bus failure, until a valid reading arrives.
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

    /// Keep the fetch and read together, even across a yield in the I²C adapter.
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
}
