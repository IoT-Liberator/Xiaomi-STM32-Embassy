//! Single bus owner for all OLED settings. At boot, publish one immutable
//! snapshot after two matching reads. The control task in settings.rs can
//! stage individual changes without keeping a second copy of this image.
//! `writer` calls `Storage::flush_next` in `mcu/crates/purifier-storage/src/sync.rs`.
//! `Storage::write_verified` reads back the programmed bytes before confirming
//! an ordinary field or grouped record. For filter wear, filter_mirror.rs
//! restores the account in ../filter/account.rs and submits reconciled
//! changes to eeprom/filter_queue.rs. Only the full record layout exposes
//! the original V17 fields in purifier-storage/src/layout/full_records.rs.
use crate::runtime::shared_bus::SharedBus;
use embassy_sync::{
    blocking_mutex::{CriticalSectionMutex, raw::CriticalSectionRawMutex},
    signal::Signal,
};
use embassy_time::{Delay, Duration, Timer, with_timeout};
use purifier_sensors::bus::Shared;
use purifier_storage::layout::full_records::Cell;
pub(super) use purifier_storage::layout::full_records::FilterId;
use purifier_storage::{
    Storage, Sync,
    layout::{Layout, UsageCounter},
};

mod filter_queue;
pub use filter_queue::{filter_id, filter_seed, save_filter, save_filter_use};

const LOAD_ATTEMPTS: u8 = 3;
const LOAD_RETRY_MS: u64 = 100;
pub(crate) const LAYOUT: Layout = Layout::new(crate::MODEL);
const MIRROR: bool = LAYOUT.mirrors_filter();
const LEN: usize = LAYOUT.read_len();
const SLOTS: usize = LAYOUT.slot_count();
const ADDRESS: u8 = crate::MODEL
    .product()
    .board
    .i2c_address(purifier_profiles::devices::EEPROM)
    .expect("one EEPROM must be declared on the board");
const EEPROM: drv_ee24::Ee24 = match drv_ee24::Ee24::new(ADDRESS, LEN) {
    Some(device) => device,
    None => panic!("invalid EEPROM geometry"),
};
static SETTINGS: Storage<Layout, SLOTS> = Storage::new(EEPROM, LAYOUT);

/// Result of the start-up read-out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, defmt::Format)]
pub enum NvState {
    /// The read-out has not finished.
    Pending,
    /// A verified image matches the layout.
    Recognised,
    /// A verified image does not match the layout.
    Unrecognised,
    /// No verified image could be read.
    Unreadable,
}

type BootRead = (NvState, Option<&'static [u8; LEN]>);
static BOOT: CriticalSectionMutex<core::cell::Cell<BootRead>> =
    CriticalSectionMutex::new(core::cell::Cell::new((NvState::Pending, None)));

/// Release the tag reader when the startup read has finished, including
/// after a failed read. The reader does not own the settings bus lifecycle.
pub(super) static BUS_READY: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// The first input poll may require restored auxiliary controls.
pub(super) static LOADED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static SAVE: Signal<CriticalSectionRawMutex, ()> = Signal::new();

pub fn state() -> NvState {
    BOOT.lock(|slot| slot.get().0)
}

/// Keep even a verified foreign image intact. Only recognised images are
/// eligible for restoration or writeback.
pub(super) fn recognised_image() -> Option<&'static [u8; LEN]> {
    BOOT.lock(|slot| match slot.get() {
        (NvState::Recognised, image) => image,
        _ => None,
    })
}

/// Storage fault on the link. A pending read is not a failure.
pub fn fault() -> bool {
    match state() {
        NvState::Unreadable => true,
        NvState::Unrecognised => true,
        NvState::Pending | NvState::Recognised => false,
    }
}

/// Read each page twice. Settings::start decides which inputs can run concurrently.
async fn load(bus: &mut impl embedded_hal_async::i2c::I2c, image: &mut [u8; LEN]) -> Option<bool> {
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
    result
}

async fn read(bus: &mut impl embedded_hal_async::i2c::I2c, image: &'static mut [u8; LEN]) {
    let result = match load(bus, image).await {
        Some(true) => {
            defmt::info!("nv: recognised digest={=u32:08x}", drv_ee24::digest(image));
            NvState::Recognised
        }
        Some(false) => {
            defmt::warn!(
                "nv: unrecognised digest={=u32:08x}",
                drv_ee24::digest(image)
            );
            NvState::Unrecognised
        }
        None => NvState::Unreadable,
    };
    if result == NvState::Unreadable {
        defmt::warn!("nv: unreadable");
    }
    let verified = (result != NvState::Unreadable).then_some(&*image);
    BOOT.lock(|slot| slot.set((result, verified)));
    BUS_READY.signal(());
    LOADED.signal(());
    crate::status::wake();
}

/// Submit one mapped field. The desired value remains pending until
/// the writer reads back the bytes it actually programmed.
pub(super) fn want_slot(slot: usize, value: u32) {
    stage_slot(slot, value);
}

fn stage_slot(slot: usize, value: u32) -> bool {
    if state() == NvState::Recognised && SETTINGS.want(slot, value) {
        SAVE.signal(());
        true
    } else {
        false
    }
}

pub(super) fn record_value(cell: Cell) -> Option<u32> {
    SETTINGS.value(LAYOUT.record_slot(cell)?)
}

/// Only a mapped six-word calibration can replace the active speed table.
pub(super) fn level_speeds() -> Option<[u32; 6]> {
    let mut levels = [0; 6];
    for (i, dst) in levels.iter_mut().enumerate() {
        *dst = SETTINGS.value(LAYOUT.level_slot(i)?)?;
    }
    Some(levels)
}

pub(super) fn filter_max_hours() -> Option<u32> {
    SETTINGS.value(LAYOUT.filter_lifetime_slot()?)
}

pub(super) fn stage_record(cell: Cell, value: u32) -> bool {
    LAYOUT
        .record_slot(cell)
        .is_some_and(|slot| stage_slot(slot, value))
}

pub(super) fn usage_counter(counter: UsageCounter) -> Option<u32> {
    SETTINGS.value(LAYOUT.usage_counter(counter)?)
}

pub(super) fn add_usage_counter(counter: UsageCounter, amount: u32) {
    if let Some(slot) = LAYOUT.usage_counter(counter)
        && state() == NvState::Recognised
        && SETTINGS.add(slot, amount)
    {
        SAVE.signal(());
    }
}

#[embassy_executor::task]
pub(super) async fn writer(shared: &'static SharedBus) {
    let image = cortex_m::singleton!(: [u8; LEN] = [0; LEN]).expect("EEPROM boot image");
    let mut bus = Shared(shared);
    read(&mut bus, image).await;

    // A verified write yields a bus turn to the sensor and tag tasks.
    // Wake immediately on a new request and retry unresolved writes even
    // when the rest of the appliance is idle.
    const BUS_TURN: Duration = Duration::from_millis(5);
    const RECHECK: Duration = Duration::from_secs(5);
    loop {
        let _ = with_timeout(RECHECK, SAVE.wait()).await;
        purifier_boards::retained_state::note_step(purifier_core::boot::step::STORAGE);
        if MIRROR {
            filter_queue::flush(&mut bus).await;
        }
        let mut slots = 0..SLOTS;
        while let Some((slot, result)) = SETTINGS.flush_next(&mut slots, &mut bus, &mut Delay).await
        {
            match result {
                Sync::Held => break,
                // Successful writes include opaque identity words. Never log the payload.
                Sync::Saved(_) => {}
                Sync::Failed => defmt::warn!("nv: slot {} write failed", slot),
            }
            Timer::after(BUS_TURN).await;
        }
    }
}
