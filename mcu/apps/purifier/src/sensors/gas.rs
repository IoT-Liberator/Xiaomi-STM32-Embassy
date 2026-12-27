//! The gas sensor of Smartmi, read by the climate task after the climate sensor.
use crate::runtime::shared_bus::SharedBus;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::Timer;
use embedded_hal_async::i2c::I2c;
use product_inputs::{Gas, Reading, gas};
use purifier_sensors::bus::Shared;

/// The latest TVOC index, None without an answer, and the history that the settings memory keeps.
pub static TVOC: Signal<CriticalSectionRawMutex, (Option<u16>, [u8; 24])> = Signal::new();

pub struct GasSensor {
    history: Gas,
    /// Whether it takes the humidity. None until it has been identified.
    compensates: Option<bool>,
}

impl GasSensor {
    /// With the history of the last run.
    pub const fn new(history: Gas) -> Self {
        Self {
            history,
            compensates: None,
        }
    }

    /// Identify the sensor, or read it once. A failed start or a power cut of the sensor loses its
    /// measurement mode, so after a failure it is identified again.
    pub async fn step(&mut self, bus: &'static SharedBus, climate: Option<Reading>) {
        let mut bus = Shared(bus);
        let Some(compensates) = self.compensates else {
            self.compensates = identify(&mut bus).await;
            return;
        };
        let tvoc = self.read(&mut bus, climate.filter(|_| compensates)).await;
        if tvoc.is_none() {
            self.compensates = None;
        }
        TVOC.signal((tvoc, self.history.state()));
    }

    async fn read(&mut self, bus: &mut impl I2c, climate: Option<Reading>) -> Option<u16> {
        bus.write(gas::ADDRESS, &gas::MEASURE).await.ok()?;
        Timer::after_millis(gas::DELAY_MS.into()).await;
        let mut frame = [0; 6];
        bus.read(gas::ADDRESS, &mut frame).await.ok()?;
        let result = self.history.sample(&frame, climate).ok()?;
        if let Some(command) = result.compensate {
            let _ = bus.write(gas::ADDRESS, &command).await;
        }
        Some(result.tvoc)
    }
}

/// Whether the sensor takes the humidity.
async fn identify(bus: &mut impl I2c) -> Option<bool> {
    let mut serial = [0; 9];
    let mut features = [0; 3];
    for (command, len) in gas::STARTUP {
        bus.write(gas::ADDRESS, &command).await.ok()?;
        Timer::after_millis(10).await;
        match len {
            9 => bus.read(gas::ADDRESS, &mut serial).await.ok()?,
            3 => bus.read(gas::ADDRESS, &mut features).await.ok()?,
            _ => {}
        }
    }
    let features = gas::identify(&serial, &features).ok()?;
    Some(gas::supports_compensation(features))
}
