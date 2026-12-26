//! T/RH sensor polling in thread mode.
use embassy_sync::{
    blocking_mutex::raw::{CriticalSectionRawMutex, NoopRawMutex},
    mutex::Mutex,
    signal::Signal,
};
use embassy_time::{Duration, Timer};
use purifier_sensors::climate::{Climate, Sample, Step};

/// Latest valid reading and its reception time in milliseconds since boot.
pub static TH_READING: Signal<CriticalSectionRawMutex, Sample> = Signal::new();

/// Poll the sensor on the shared bus. One step (the fetch command and the read that follows
/// it) holds the bus, so no transfer to another device comes between the two, exactly as
/// when the sensor had the bus to itself; between steps the bus is free.
pub async fn poll<B: embedded_hal_async::i2c::I2c>(bus: &Mutex<NoopRawMutex, B>) -> ! {
    let mut sensor = Climate::default();
    let mut errors = 0u32;
    let mut first = true;
    // A bus failure is counted once (MIIO 15:9, kept in the EEPROM as v17 counts I²C
    // failures), until a step succeeds again: an absent sensor does not wear the EEPROM.
    loop {
        match sensor
            .periodic(bus, || embassy_time::Instant::now().as_millis())
            .await
        {
            Step::Sample((now_ms, reading)) => {
                purifier_boards::boot_attempt::note_step(
                    purifier_boards::boot_attempt::step::CLIMATE,
                );
                if first {
                    defmt::info!(
                        "th: first reading temp={} rh={}",
                        reading.temp_decic,
                        reading.rh_permille
                    );
                    first = false;
                }
                TH_READING.signal((now_ms, reading));
            }
            Step::Started => {}
            Step::Failure(error, new_outage) => {
                errors = errors.saturating_add(1);
                if new_outage {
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
        Timer::after(Duration::from_millis(u64::from(
            purifier_boards::TH_POLL_MS,
        )))
        .await;
    }
}
