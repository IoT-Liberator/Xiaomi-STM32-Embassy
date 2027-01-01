//! The climate sensor on a shared bus: a SHT3x, which measures by itself, or a SHT4x, which
//! measures on request. `apps/purifier/src/sensors/climate.rs` asks it once a second.
use drv_sht3x::{Error, FRAME_LEN, Reading, Sht3x};
use drv_sht4x::{Conversion, MEASURE};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, mutex::Mutex};
use embedded_hal_async::{delay::DelayNs, i2c::I2c};

/// A successful reading is stamped when received, before any consumer wakes.
pub type Sample = (u64, Reading);

/// A kind of climate sensor. A type for each, so that a controller carries only the code of its own.
#[allow(async_fn_in_trait)] // One executor, no Send needed.
pub trait Measure {
    /// Ask once. None: the sensor has only been started.
    async fn measure<B: I2c>(
        &mut self,
        bus: &Mutex<NoopRawMutex, B>,
        delay: &mut impl DelayNs,
    ) -> Result<Option<Reading>, Error<B::Error>>;
}

impl Measure for Sht3x {
    /// Its two transfers stay together, even across a yield in the I²C adapter.
    async fn measure<B: I2c>(
        &mut self,
        bus: &Mutex<NoopRawMutex, B>,
        _delay: &mut impl DelayNs,
    ) -> Result<Option<Reading>, Error<B::Error>> {
        let mut bus = bus.lock().await;
        self.step(&mut *bus).await
    }
}

/// An on-request climate sensor at the board-wired address.
pub struct Sht4x {
    address: u8,
    conversion: Conversion,
}

impl Sht4x {
    /// Choose the board address and the product's conversion contract.
    #[must_use]
    pub const fn new(address: u8, conversion: Conversion) -> Self {
        Self {
            address,
            conversion,
        }
    }
}

impl Measure for Sht4x {
    /// Other clients can use the bus while it measures.
    async fn measure<B: I2c>(
        &mut self,
        bus: &Mutex<NoopRawMutex, B>,
        delay: &mut impl DelayNs,
    ) -> Result<Option<Reading>, Error<B::Error>> {
        let written = bus.lock().await.write(self.address, &[MEASURE]).await;
        written.map_err(Error::Bus)?;
        delay.delay_ms(self.conversion.delay_ms()).await;
        let mut frame = [0; FRAME_LEN];
        let read = bus.lock().await.read(self.address, &mut frame).await;
        read.map_err(Error::Bus)?;
        self.conversion
            .decode(&frame)
            .map(Some)
            .map_err(Error::Frame)
    }
}

/// The sensor and whether its bus fails.
pub struct Climate<S> {
    sensor: S,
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

impl<S: Measure> Climate<S> {
    /// The sensor has not been asked yet.
    #[must_use]
    pub const fn new(sensor: S) -> Self {
        Self {
            sensor,
            failing: false,
        }
    }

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

    /// Ask the sensor once.
    pub async fn step<B: I2c>(
        &mut self,
        bus: &Mutex<NoopRawMutex, B>,
        delay: &mut impl DelayNs,
        now: impl FnOnce() -> u64,
    ) -> Step<B::Error> {
        let result = self.sensor.measure(bus, delay).await;
        self.observe(result, now)
    }
}
