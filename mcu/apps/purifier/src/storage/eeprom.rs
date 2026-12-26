//! The settings memory (EEPROM) of the 3H: read at the start, then kept at what the firmware
//! wants there.
//!
//! The fields are those of the original firmware (`docs/EEPROM_LAYOUT.md`), so that the settings
//! stay when one replaces the other. Each [`Cell`] keeps the stored word and the wanted one, and
//! the writer brings the device to the wanted words and confirms them by read-back. The filter
//! has an ordered write for the UID and use across two pages. Only recognised images are
//! written. [`image`] stays as it was read at the start.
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
pub use mb3::FilterId;
static SETTINGS: Storage<Layout, { Cell::COUNT }> = Storage::new(EEPROM, Layout::new(crate::MODEL));
#[derive(Clone, Copy, PartialEq, Eq)]
struct FilterRequest {
    filter_id: Option<[u8; 7]>,
    used: Option<u32>,
}
static FILTER: embassy_sync::blocking_mutex::CriticalSectionMutex<core::cell::Cell<FilterRequest>> =
    embassy_sync::blocking_mutex::CriticalSectionMutex::new(core::cell::Cell::new(FilterRequest {
        filter_id: None,
        used: None,
    }));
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
    FILTER.lock(|request| {
        request.set(FilterRequest {
            used: Some(used),
            ..request.get()
        })
    });
    SAVE.signal(());
}

/// Identity associated with the running account, or the state recovered at boot.
pub fn filter_id() -> FilterId {
    FILTER.lock(|request| request.get().filter_id).map_or_else(
        || SETTINGS.filter_id().unwrap_or(FilterId::Unset),
        FilterId::Known,
    )
}

/// Pair a complete tag read with its adopted use or the unchanged stock word.
pub fn save_filter(filter_id: [u8; 7], adopted_use: Option<u32>) {
    let stored = value(Cell::FILTER_USE);
    FILTER.lock(|request| {
        request.set(FilterRequest {
            filter_id: Some(filter_id),
            used: adopted_use.or(request.get().used).or(stored),
        });
    });
    SAVE.signal(());
}

/// Add `seconds` to `USE_TIME`, as v17 adds 300 every 300 running passes.
pub fn add_use_time(seconds: u32) {
    add(Cell::USE_TIME, seconds);
}

/// Add to a counter in the recognised image.
pub fn add(cell: Cell, amount: u32) {
    if state() == NvState::Recognised && SETTINGS.add(cell.index(), amount) {
        SAVE.signal(());
    }
}

/// Ask for `cell` to hold `value` in the recognised image.
pub fn want(cell: Cell, value: u32) {
    want_slot(cell.index(), value);
}

/// Submit a field after restore. The control task retains startup commands
/// separately until the EEPROM image is known.
pub fn want_slot(slot: usize, value: u32) {
    if state() == NvState::Recognised && SETTINGS.want(slot, value) {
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
#[embassy_executor::task]
pub async fn writer(
    shared: &'static crate::runtime::shared_bus::SharedBus,
    image: &'static mut [u8; mb3::SIZE],
) {
    run(&mut purifier_sensors::bus::Shared(shared), image).await;
}

async fn run<B: embedded_hal_async::i2c::I2c>(bus: &mut B, image: &'static mut [u8; mb3::SIZE]) {
    load(bus, image).await;
    let mut held_logged = false;
    loop {
        // Woken by a new value, and every few seconds for a write to try again.
        let _ = embassy_time::with_timeout(embassy_time::Duration::from_secs(5), SAVE.wait()).await;
        purifier_boards::boot_attempt::note_step(purifier_boards::boot_attempt::step::STORAGE);
        let pending = FILTER.lock(core::cell::Cell::get);
        if state() == NvState::Recognised
            && let Some(used) = pending.used
        {
            if SETTINGS
                .persist_filter_use(bus, &mut embassy_time::Delay, pending.filter_id, used)
                .await
            {
                FILTER.lock(|request| {
                    if request.get() == pending {
                        request.set(FilterRequest {
                            used: None,
                            ..pending
                        });
                    }
                });
            } else {
                defmt::warn!("nv: filter use or identity write failed");
            }
        }
        SETTINGS
            .flush_mb3_settings(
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
