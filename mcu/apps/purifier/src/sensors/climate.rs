//! Temperature and humidity plus gas sensing when fitted.
//! See ../runtime/ports.rs for the bus assignment and task startup.
//! The control loop takes the latest values from here.
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use purifier_sensors::climate::Sample;

/// Latest valid reading and its reception time in milliseconds since boot.
pub static TH_READING: Signal<CriticalSectionRawMutex, Sample> = Signal::new();

#[cfg(any(climate_sensor = "sht3x", climate_sensor = "sht4x"))]
pub(crate) use reader::{ATTACHMENT, climate_task};

#[cfg(any(climate_sensor = "sht3x", climate_sensor = "sht4x"))]
mod reader {
    use super::TH_READING;
    use crate::runtime::shared_bus::SharedBus;
    use embassy_time::{Delay, Duration, Instant, Timer};
    use purifier_boards::retained_state::note_step;
    use purifier_core::boot::step;
    use purifier_profiles::sensors::ClimateSensor;
    use purifier_sensors::climate::{Climate, Step};

    pub(crate) const ATTACHMENT: ClimateSensor = crate::MODEL
        .product()
        .board
        .climate_sensor()
        .expect("climate task requires a temperature and humidity sensor");

    #[cfg(climate_sensor = "sht3x")]
    const SENSOR: drv_sht3x::Sht3x = {
        let ClimateSensor::Sht3x(route) = ATTACHMENT else {
            panic!("one SHT3x must be declared on the board");
        };
        drv_sht3x::Sht3x::with_address(route.address)
    };
    #[cfg(climate_sensor = "sht4x")]
    const SENSOR: purifier_sensors::climate::Sht4x = {
        let ClimateSensor::Sht4x { route, conversion } = ATTACHMENT else {
            panic!("one SHT4x must be declared on the board");
        };
        purifier_sensors::climate::Sht4x::new(route.address, conversion)
    };

    /// Periodic SHT3x sampling and SGP30 baseline estimation both run at 1 Hz.
    const PERIOD: Duration = Duration::from_secs(1);

    #[embassy_executor::task]
    pub async fn climate_task(
        bus: &'static SharedBus,
        #[cfg(sgp30)] gas: (&'static SharedBus, crate::sensors::gas::GasSensor),
    ) {
        #[cfg(sgp30)]
        let (gas_bus, mut gas) = gas;
        let mut sensor = Climate::new(SENSOR);
        let mut errors = 0u32;
        let mut first = true;
        loop {
            note_step(step::CLIMATE);
            let now = || Instant::now().as_millis();
            #[cfg(sgp30)]
            let next = Instant::now() + PERIOD;
            #[cfg(sgp30)]
            let mut fresh = None;
            match sensor.step(bus, &mut Delay, now).await {
                Step::Sample((at_ms, reading)) => {
                    if first {
                        defmt::info!(
                            "th: first reading temp={} rh={}",
                            reading.temp_decic,
                            reading.rh_permille
                        );
                        first = false;
                    }
                    TH_READING.signal((at_ms, reading));
                    #[cfg(sgp30)]
                    {
                        fresh = Some(reading);
                    }
                }
                Step::Started => {}
                Step::Failure(error, new_outage) => {
                    errors = errors.saturating_add(1);
                    if new_outage {
                        crate::storage::record_climate_outage();
                    }
                    if errors.is_power_of_two() {
                        match error {
                            drv_sht3x::Error::Bus(_) => defmt::warn!("th bus errors: {}", errors),
                            drv_sht3x::Error::Frame(_) => {
                                defmt::warn!("th frame errors: {}", errors)
                            }
                        }
                    }
                }
            }
            let climate_deadline = Instant::now() + PERIOD;
            #[cfg(sgp30)]
            {
                gas.step(gas_bus, fresh).await;
                if gas.active() {
                    // Charge conversion waits to the current period rather than
                    // letting them accumulate in the IAQ baseline clock.
                    Timer::at(next).await;
                    continue;
                }
            }
            Timer::at(climate_deadline).await;
        }
    }
}
