//! Temperature and humidity plus any gas sensor on the same bus.
//! The control loop takes the latest values from here.
use crate::runtime::shared_bus::SharedBus;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Delay, Duration, Instant, Timer};
use purifier_boards::retained_state::note_step;
use purifier_core::boot::step;
use purifier_sensors::climate::{Climate, Sample, Step};

/// Latest valid reading and its reception time in milliseconds since boot.
pub static TH_READING: Signal<CriticalSectionRawMutex, Sample> = Signal::new();

#[cfg(any(hardware = "mb3", hardware = "za1"))]
const SENSOR: drv_sht3x::Sht3x = drv_sht3x::Sht3x::new();
#[cfg(any(hardware = "meb1", hardware = "mb5", hardware = "vb4"))]
const SENSOR: drv_sht4x::Conversion = product_inputs::on_request_climate(crate::MODEL).unwrap();

/// Periodic SHT3x sampling and SGP30 baseline estimation both run at 1 Hz.
const PERIOD: Duration = Duration::from_secs(1);

#[embassy_executor::task]
pub async fn climate_task(
    bus: &'static SharedBus,
    #[cfg(any(hardware = "za1", hardware = "meb1"))] mut gas: super::gas::GasSensor,
) {
    let mut sensor = Climate::new(SENSOR);
    let mut errors = 0u32;
    let mut first = true;
    loop {
        note_step(step::CLIMATE);
        let now = || Instant::now().as_millis();
        #[cfg(any(hardware = "za1", hardware = "meb1"))]
        let next = Instant::now() + PERIOD;
        #[cfg(any(hardware = "za1", hardware = "meb1"))]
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
                #[cfg(any(hardware = "za1", hardware = "meb1"))]
                {
                    fresh = Some(reading);
                }
            }
            Step::Started => {}
            Step::Failure(error, _new_outage) => {
                errors = errors.saturating_add(1);
                // A bus failure is counted once (MIIO 15:9, kept in the EEPROM as v17 counts I²C
                // failures), until a step succeeds again: an absent sensor does not wear the EEPROM.
                #[cfg(hardware = "mb3")]
                if _new_outage {
                    crate::storage::eeprom::add(crate::storage::eeprom::Cell::I2C_ERRORS, 1);
                }
                if errors.is_power_of_two() {
                    match error {
                        drv_sht3x::Error::Bus(_) => defmt::warn!("th bus errors: {}", errors),
                        drv_sht3x::Error::Frame(_) => defmt::warn!("th frame errors: {}", errors),
                    }
                }
            }
        }
        let climate_deadline = Instant::now() + PERIOD;
        #[cfg(any(hardware = "za1", hardware = "meb1"))]
        {
            gas.step(bus, fresh).await;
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
