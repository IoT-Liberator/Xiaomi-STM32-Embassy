//! The settings memory (EEPROM) of the 3H: read at the start, then kept at what the firmware
//! wants there.
//!
//! The fields are those of the original firmware (`docs/EEPROM_LAYOUT.md`), so that the settings
//! stay when one replaces the other. Each [`Cell`] keeps the stored word and the wanted one, and
//! the writer brings the device to the wanted words, one page write for each, read back. It
//! writes only into an image with the model marker. [`image`] stays as it was read at the start.
//! The layout in crates/purifier-storage/src/layout.rs uses layout/mb3.rs
//! for the marker and field addresses. `settings.rs` handles commands during restore. The write and
//! readback are in `mcu/crates/purifier-storage/src/sync.rs`.
use core::sync::atomic::{AtomicU8, Ordering};
use purifier_storage::layout::{Layout, mb3};
use purifier_storage::{Storage, Sync};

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
    core::cell::Cell<Option<&'static [u8; mb3::SIZE]>>,
> = embassy_sync::blocking_mutex::CriticalSectionMutex::new(core::cell::Cell::new(None));
pub use mb3::Cell;
static SETTINGS: Storage<Layout, { Cell::COUNT }> = Storage::new(EEPROM, Layout::new(crate::MODEL));
static SAVE: embassy_sync::signal::Signal<
    embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
    (),
> = embassy_sync::signal::Signal::new();
static STATE: AtomicU8 = AtomicU8::new(NvState::Pending as u8);
const EEPROM: drv_ee24::Ee24 = match drv_ee24::Ee24::new(mb3::I2C_ADDRESS, mb3::SIZE) {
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
pub fn image() -> Option<&'static [u8; mb3::SIZE]> {
    IMAGE.lock(|image| image.get())
}
/// Ask for `FILTER_USE` to become `used` weighted seconds (`docs/EEPROM_LAYOUT.md`).
pub fn save_filter_use(used: u32) {
    want(Cell::FILTER_USE, used);
}

/// UID of the filter `FILTER_USE` belongs to. `None` until this firmware has seen a tag (v17
/// keeps no UID), or without a recognised image.
pub fn filter_uid() -> Option<[u8; 7]> {
    mb3::filter_uid([value(Cell::FILTER_UID_LO)?, value(Cell::FILTER_UID_HI)?])
}

/// Remember the filter whose weighted use is kept in EEPROM.
pub fn save_filter_uid(uid: [u8; 7]) {
    let [lo, hi] = mb3::uid_words(uid);
    want(Cell::FILTER_UID_LO, lo);
    want(Cell::FILTER_UID_HI, hi);
}

/// Add `seconds` to `USE_TIME`, as v17 adds 300 every 300 running passes (`0x0800F344`).
pub fn add_use_time(seconds: u32) {
    add(Cell::USE_TIME, seconds);
}

/// Add to a counter cell. It wraps.
pub fn add(cell: Cell, amount: u32) {
    if SETTINGS.add(cell.index(), amount) {
        SAVE.signal(());
    }
}

/// Ask for `cell` to hold `value`. The newest value wins; it is written once a recognised
/// image is loaded.
pub fn want(cell: Cell, value: u32) {
    want_slot(cell.index(), value);
}

/// Submit a field selected by the shared settings codec.
pub fn want_slot(slot: usize, value: u32) {
    if SETTINGS.want(slot, value) {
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

/// Load the image, then keep the written fields at their targets.
pub async fn run<B: embedded_hal_async::i2c::I2c>(
    bus: &mut B,
    image: &'static mut [u8; mb3::SIZE],
) {
    load(bus, image).await;
    let mut held_logged = false;
    loop {
        // Woken by a new value, and every few seconds for a write to try again.
        let _ = embassy_time::with_timeout(embassy_time::Duration::from_secs(5), SAVE.wait()).await;
        purifier_boards::boot_attempt::note_step(purifier_boards::boot_attempt::step::STORAGE);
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

/// Level for the link: unreadable or unrecognised (no v17 model marker).
pub fn fault() -> bool {
    match state() {
        NvState::Unreadable => true,
        NvState::Unrecognised => true,
        NvState::Pending | NvState::Recognised => false,
    }
}
/// Read and verify the image, and keep it.
pub async fn load<B: embedded_hal_async::i2c::I2c>(
    bus: &mut B,
    image: &'static mut [u8; mb3::SIZE],
) {
    let mut result = NvState::Unreadable;
    for n in 1..=purifier_boards::NV_LOAD_ATTEMPTS {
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
        if n < purifier_boards::NV_LOAD_ATTEMPTS {
            // The pause does not hold the bus.
            embassy_time::Timer::after_millis(u64::from(purifier_boards::NV_RETRY_MS)).await;
        }
    }
    if result == NvState::Unreadable {
        defmt::warn!("nv: unreadable");
    }
    let shared: &'static [u8; mb3::SIZE] = image;
    if matches!(result, NvState::Recognised | NvState::Unrecognised) {
        IMAGE.lock(|slot| slot.set(Some(shared)));
    }
    STATE.store(result as u8, Ordering::Release);
    crate::status::wake();
}
