//! One EEPROM task and one verified read path. The full image includes
//! calibration and an ordered filter record. Prefix layouts preserve unknown
//! words and let the task confirm one field at a time between sensor samples.
//! The controller receives 3H settings through settings/full_image.rs and
//! the other OLED layouts through settings/prefix.rs. Write verification
//! lives in crates/purifier-storage/src/sync.rs.
use crate::runtime::shared_bus::SharedBus;
use purifier_sensors::bus::Shared;
use purifier_storage::{Storage, layout::Layout};
#[cfg(hardware = "mb3")]
mod image;
#[cfg(hardware = "mb3")]
pub(crate) use image::*;

const LOAD_ATTEMPTS: u8 = 3;
const LOAD_RETRY_MS: u64 = 100;
const LAYOUT: Layout = Layout::new(crate::MODEL);
#[cfg(hardware = "mb3")]
pub const LEN: usize = purifier_storage::layout::mb3::SIZE;
#[cfg(not(hardware = "mb3"))]
pub const LEN: usize = LAYOUT.prefix_len().div_ceil(drv_ee24::CHUNK) * drv_ee24::CHUNK;
#[cfg(hardware = "mb3")]
const FIELDS: usize = Cell::COUNT;
#[cfg(not(hardware = "mb3"))]
const FIELDS: usize = 64;
const EEPROM: drv_ee24::Ee24 = match drv_ee24::Ee24::new(0x50, LEN) {
    Some(device) => device,
    None => panic!("invalid EEPROM geometry"),
};
pub(super) static SETTINGS: Storage<Layout, FIELDS> = Storage::new(EEPROM, LAYOUT);

/// The reader shares this bus. Let the settings read finish first so a
/// missing tag reader cannot delay the initial calibrated motor command.
/// A failed load releases the bus too. Only the reader consumes this signal.
pub(super) static BUS_READY: embassy_sync::signal::Signal<
    embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
    (),
> = embassy_sync::signal::Signal::new();

/// Read each page twice. On 3H the long image read can overlap operator
/// commands. Prefix boards must have their stored gas and control state first.
pub(super) async fn load(
    bus: &mut impl embedded_hal_async::i2c::I2c,
    image: &mut [u8; LEN],
) -> Option<bool> {
    let mut result = None;
    for attempt in 1..=LOAD_ATTEMPTS {
        match SETTINGS.load(bus, &mut *image).await {
            Ok(recognised) => {
                result = Some(recognised);
                break;
            }
            Err(error) => match error {
                drv_ee24::LoadError::Bus { offset, .. } => defmt::warn!(
                    "nv: load attempt {} failed: bus error at {}",
                    attempt,
                    offset
                ),
                drv_ee24::LoadError::Mismatch { offset } => defmt::warn!(
                    "nv: load attempt {} failed: mismatch at {}",
                    attempt,
                    offset
                ),
                drv_ee24::LoadError::Length => {
                    defmt::warn!("nv: load attempt {} failed: invalid length", attempt)
                }
            },
        }
        if attempt < LOAD_ATTEMPTS {
            embassy_time::Timer::after_millis(LOAD_RETRY_MS).await;
        }
    }
    BUS_READY.signal(());
    result
}

#[embassy_executor::task]
pub async fn writer(
    shared: &'static SharedBus,
    #[cfg(hardware = "mb3")] image: &'static mut [u8; LEN],
) {
    let mut bus = Shared(shared);
    #[cfg(hardware = "mb3")]
    let mut held_logged = {
        image::read(&mut bus, image).await;
        false
    };
    #[cfg(not(hardware = "mb3"))]
    let mut cursor = 0;
    loop {
        #[cfg(hardware = "mb3")]
        let _ =
            embassy_time::with_timeout(embassy_time::Duration::from_secs(5), image::SAVE.wait())
                .await;
        #[cfg(not(hardware = "mb3"))]
        embassy_time::Timer::after_millis(5).await;
        purifier_boards::retained_state::note_step(purifier_core::boot::step::STORAGE);
        #[cfg(hardware = "mb3")]
        image::flush(&mut bus, &mut held_logged).await;
        #[cfg(not(hardware = "mb3"))]
        SETTINGS
            .flush_next(&mut cursor, &mut bus, &mut embassy_time::Delay)
            .await;
    }
}
