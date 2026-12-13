//! The EEPROM is written only into a recognised v17 image, as v17 writes it (owner,
//! 2026-12-05: the units are backed up over SWD; the host's backup confirmation is logged and
//! no longer gates the writes). The backup messages serve the image loaded at start, which
//! stays as it was read.
//!
//! The written fields are v17's own (`docs/rust-rewrite/MIIO_PARITY.md`): each [`Cell`] keeps
//! the stored word and the word the firmware wants there, and the writer brings the device to
//! the wanted words, one page write per word, each read back. Only into a recognised image.
use core::sync::atomic::{AtomicU8, Ordering};
use purifier_sensors::storage::{Codec, Field, Storage, Sync};

/// Result of the start-up read-out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, defmt::Format)]
#[repr(u8)]
pub enum NvState {
    /// The read-out has not finished.
    Pending = 0,
    /// A verified image contains the model marker.
    Recognised = 1,
    /// A verified image lacks the model marker.
    Unrecognised = 2,
    /// No verified image could be read.
    Unreadable = 3,
}
static IMAGE: embassy_sync::blocking_mutex::CriticalSectionMutex<
    core::cell::Cell<Option<&'static [u8; eeprom_3h::SIZE]>>,
> = embassy_sync::blocking_mutex::CriticalSectionMutex::new(core::cell::Cell::new(None));
pub use eeprom_3h::Cell;
/// The 3H codec is a table of little-endian words, including two private UID cells.
struct V17;
impl Codec for V17 {
    fn recognises(&self, image: &[u8]) -> bool {
        eeprom_3h::recognises(image)
    }
    fn field(&self, index: usize) -> Option<Field> {
        let (name, address, writable) = Cell::mapping(index)?;
        Some(Field {
            name,
            address,
            width: 4,
            writable,
        })
    }
}
static SETTINGS: Storage<V17, { Cell::COUNT }> = Storage::new(EEPROM, V17);
static SAVE: embassy_sync::signal::Signal<
    embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
    (),
> = embassy_sync::signal::Signal::new();
static STATE: AtomicU8 = AtomicU8::new(NvState::Pending as u8);
#[cfg(feature = "sim")]
const RETRY_PAUSE_MS: u32 = 700;
#[cfg(not(feature = "sim"))]
const RETRY_PAUSE_MS: u32 = board_3h::NV_RETRY_MS;
const EEPROM: drv_ee24::Ee24 = match drv_ee24::Ee24::new(eeprom_3h::I2C_ADDRESS, eeprom_3h::SIZE) {
    Some(device) => device,
    None => panic!("invalid EEPROM geometry"),
};

/// Current read-out state.
pub fn state() -> NvState {
    match STATE.load(Ordering::Acquire) {
        1 => NvState::Recognised,
        2 => NvState::Unrecognised,
        3 => NvState::Unreadable,
        _ => NvState::Pending,
    }
}
/// Retained verified image, if available.
pub fn image() -> Option<&'static [u8; eeprom_3h::SIZE]> {
    IMAGE.lock(|image| image.get())
}
/// Ask for `FILTER_USE` to become `used` weighted seconds (EEPROM_LAYOUT.md §3).
pub fn save_filter_use(used: u32) {
    want(Cell::FILTER_USE, used);
}

/// UID of the filter `FILTER_USE` belongs to. `None` until this firmware has seen a tag (v17
/// keeps no UID), or without a recognised image.
pub fn filter_uid() -> Option<[u8; 7]> {
    eeprom_3h::filter_uid([value(Cell::FILTER_UID_LO)?, value(Cell::FILTER_UID_HI)?])
}

/// Remember the filter whose weighted use is kept in EEPROM.
pub fn save_filter_uid(uid: [u8; 7]) {
    let [lo, hi] = eeprom_3h::uid_words(uid);
    want(Cell::FILTER_UID_LO, lo);
    want(Cell::FILTER_UID_HI, hi);
}

/// Add `seconds` to `USE_TIME`, as v17 adds 300 every 300 running passes (`0x0800F344`).
pub fn add_use_time(seconds: u32) {
    add(Cell::USE_TIME, seconds);
}

/// Add to a counter cell, saturating.
pub fn add(cell: Cell, amount: u32) {
    if SETTINGS.add(cell.index(), amount) {
        SAVE.signal(());
    }
}

/// Ask for `cell` to hold `value`. The newest value wins; it is written once a recognised
/// image is loaded and writes are allowed.
pub fn want(cell: Cell, value: u32) {
    if SETTINGS.want(cell.index(), value) {
        SAVE.signal(());
    }
}

/// The value `cell` will hold: the stored word, or a newer wanted one. `None` unless a
/// recognised image was read.
pub fn value(cell: Cell) -> Option<u32> {
    (state() == NvState::Recognised)
        .then(|| SETTINGS.value(cell.index()))
        .flatten()
}

/// Load the image, then keep the written fields at their targets, when it is allowed.
pub async fn run<B: embedded_hal_async::i2c::I2c>(
    bus: &mut B,
    image: &'static mut [u8; eeprom_3h::SIZE],
) {
    load(bus, image).await;
    let mut held_logged = false;
    loop {
        // Woken by a new value, and every few seconds for a confirmation that came later or a
        // write to try again.
        let _ = embassy_time::with_timeout(embassy_time::Duration::from_secs(5), SAVE.wait()).await;
        SETTINGS
            .flush(
                bus,
                &mut embassy_time::Delay,
                |name, outcome| match outcome {
                    Sync::Held if !held_logged => {
                        defmt::info!("nv: write held: no recognised image");
                        held_logged = true;
                    }
                    Sync::Held => {}
                    Sync::Saved(value) => defmt::info!("nv: {} = {} written", name, value),
                    Sync::Failed => defmt::warn!("nv: {} write failed", name),
                },
            )
            .await;
    }
}

/// Stored weighted seconds and maximum hours, available only for a recognised image.
pub fn filter_seed() -> Option<(u32, u32)> {
    Some((value(Cell::FILTER_USE)?, value(Cell::FILTER_MAX)?))
}

/// Curve inputs of a recognised image: the "good" AQI threshold and the six level speeds
/// (rpm), as they are now (a MIIO write changes them).
pub fn curve_words() -> Option<(u32, [u32; 6])> {
    let threshold = value(Cell::AQI_GOOD)?;
    let mut speeds = [0u32; 6];
    for (i, slot) in speeds.iter_mut().enumerate() {
        *slot = value(Cell::level_speed(i))?;
    }
    Some((threshold, speeds))
}

/// Level for the link: unreadable or unrecognised (no v17 model marker).
pub fn fault() -> bool {
    match state() {
        NvState::Unreadable => true,
        NvState::Unrecognised => !cfg!(feature = "mutant-nv-marker-ignored"),
        NvState::Pending | NvState::Recognised => false,
    }
}
/// Read and verify the image, retaining it for the backup messages.
pub async fn load<B: embedded_hal_async::i2c::I2c>(
    bus: &mut B,
    image: &'static mut [u8; eeprom_3h::SIZE],
) {
    let mut result = NvState::Unreadable;
    for n in 1..=board_3h::NV_LOAD_ATTEMPTS {
        match SETTINGS.load(bus, &mut *image).await {
            Ok(recognised) => {
                result = if recognised {
                    defmt::info!("nv: recognised digest={=u32:08x}", drv_ee24::digest(image));
                    NvState::Recognised
                } else {
                    defmt::warn!(
                        "nv: unrecognised digest={=u32:08x}",
                        drv_ee24::digest(image)
                    );
                    NvState::Unrecognised
                };
                break;
            }
            Err(drv_ee24::LoadError::Bus { offset, .. }) => {
                defmt::warn!("nv: load attempt {} failed: bus error at {}", n, offset);
            }
            Err(drv_ee24::LoadError::Mismatch { offset }) => {
                defmt::warn!("nv: load attempt {} failed: mismatch at {}", n, offset);
            }
            Err(drv_ee24::LoadError::Length) => {
                defmt::warn!("nv: load attempt {} failed: invalid length", n);
            }
        }
        if n < board_3h::NV_LOAD_ATTEMPTS {
            // A sim image read takes about 0.13 s, so three attempts and the 100 ms
            // pause finish at 0.59 s. The offer is not sent until 1 s, and a fault
            // already set by then is baseline state rather than an event. This gap
            // lets that failure happen after the baseline. It does not hold the bus.
            // Hardware keeps NV_RETRY_MS.
            embassy_time::Timer::after_millis(u64::from(RETRY_PAUSE_MS)).await;
        }
    }
    if result == NvState::Unreadable {
        defmt::warn!("nv: unreadable");
    }
    // Simulation mutant: a data write the read-only rule forbids.
    #[cfg(feature = "mutant-nv-writes")]
    {
        let _ = bus.write(eeprom_3h::I2C_ADDRESS, &[0x1F, 0xE0, 0x00]).await;
    }
    let shared: &'static [u8; eeprom_3h::SIZE] = image;
    if matches!(result, NvState::Recognised | NvState::Unrecognised) {
        IMAGE.lock(|slot| slot.set(Some(shared)));
    }
    STATE.store(result as u8, Ordering::Release);
    crate::status::wake();
}
