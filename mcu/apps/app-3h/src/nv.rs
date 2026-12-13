//! The EEPROM is written only into a recognised v17 image, as v17 writes it (owner,
//! 2026-12-05: the units are backed up over SWD; the host's backup confirmation is logged and
//! no longer gates the writes). The backup messages serve the image loaded at start, which
//! stays as it was read.
//!
//! The written fields are v17's own (`docs/rust-rewrite/MIIO_PARITY.md`): each [`Cell`] keeps
//! the stored word and the word the firmware wants there, and the writer brings the device to
//! the wanted words, one page write per word, each read back. Only into a recognised image.
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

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
/// One EEPROM word this firmware keeps (stock v17 fields, `eeprom_3h::fields`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell(usize);
impl Cell {
    pub const FILTER_USE: Self = Self(0);
    pub const USE_TIME: Self = Self(1);
    pub const MODE: Self = Self(2);
    pub const LED_LEVEL: Self = Self(3);
    pub const RUN_STATE: Self = Self(4);
    pub const CHILD_LOCK: Self = Self(5);
    pub const BEEP: Self = Self(6);
    pub const COUNTRY: Self = Self(7);
    pub const AQI_GOOD: Self = Self(8);
    pub const FAVORITE_SPEED: Self = Self(15);
    pub const FILTER_MAX: Self = Self(16);
    pub const APP_EXTRA: Self = Self(17);
    pub const PURIFY_VOLUME: Self = Self(18);
    pub const AQI_SUM: Self = Self(19);
    pub const AQI_SAMPLES: Self = Self(20);
    /// Temperature unit (slot `0x77`, `0x02E0`; the crate maps that page as unknown).
    pub const TEMP_UNIT: Self = Self(21);
    /// Read only here: hardware version (slot `0x57`) and I²C error count.
    pub const HW_VERSION: Self = Self(22);
    pub const I2C_ERRORS: Self = Self(23);
    /// Word `i` (0–7) of the two cola fields (MIIO 15:4).
    pub const fn cola(i: usize) -> Self {
        Self(24 + if i < 8 { i } else { 7 })
    }
    /// UID of the filter whose use `FILTER_USE` holds, outside v17's table (see [`filter_uid`]).
    pub const FILTER_UID_LO: Self = Self(32);
    pub const FILTER_UID_HI: Self = Self(33);
    /// The `i`-th level speed.
    pub const fn level_speed(i: usize) -> Self {
        Self(9 + if i < 6 { i } else { 5 })
    }
}
const CELL_COUNT: usize = 34;
/// Our own words, in a page v17 never maps or reads (its table ends at `0x02DF`, plus the
/// reserved page `0x1FE0`; `0x0300..0x1FDF` reads erased on the units).
const FILTER_UID_ADDRESS: u16 = 0x0400;
/// Top byte of [`Cell::FILTER_UID_HI`] when the words hold a UID.
const FILTER_UID_TAG: u32 = 0x5A;
const fn at(field: eeprom_3h::fields::FieldInfo) -> u16 {
    field.address
}
/// Name and address of each cell, in [`Cell`] order.
const CELLS: [(&str, u16); CELL_COUNT] = {
    use eeprom_3h::fields as f;
    [
        ("filter_use", at(f::FILTER_USE.info())),
        ("use_time", at(f::USE_TIME.info())),
        ("mode", at(f::MODE.info())),
        ("led_level", at(f::LED_LEVEL.info())),
        ("run_state", at(f::RUN_STATE.info())),
        ("child_lock", at(f::CHILD_LOCK.info())),
        ("beep", at(f::BEEP_STATE.info())),
        ("country", at(f::COUNTRY.info())),
        ("aqi_good", at(f::AQI_THRESHOLD_GOOD_H.info())),
        ("level_speed[0]", at(f::LEVEL_SPEED[0].info())),
        ("level_speed[1]", at(f::LEVEL_SPEED[1].info())),
        ("level_speed[2]", at(f::LEVEL_SPEED[2].info())),
        ("level_speed[3]", at(f::LEVEL_SPEED[3].info())),
        ("level_speed[4]", at(f::LEVEL_SPEED[4].info())),
        ("level_speed[5]", at(f::LEVEL_SPEED[5].info())),
        ("favorite_speed", at(f::FAVORITE_SPEED.info())),
        ("filter_max_time", at(f::FILTER_MAX_TIME.info())),
        ("app_extra", at(f::APP_EXTRA.info())),
        ("purify_volume", at(f::PURIFY_VOLUME.info())),
        ("aqi_sum", at(f::AQI_SUM.info())),
        ("aqi_samples", at(f::AQI_SAMPLES.info())),
        ("temp_unit", slot_address(0x77)),
        ("hw_version", slot_address(0x57)),
        ("i2c_errors", at(f::I2C_RECOVERIES.info())),
        ("cola0[0]", at(f::COLA0.info())),
        ("cola0[1]", at(f::COLA0.info()) + 4),
        ("cola0[2]", at(f::COLA0.info()) + 8),
        ("cola0[3]", at(f::COLA0.info()) + 12),
        ("cola1[0]", at(f::COLA1.info())),
        ("cola1[1]", at(f::COLA1.info()) + 4),
        ("cola1[2]", at(f::COLA1.info()) + 8),
        ("cola1[3]", at(f::COLA1.info()) + 12),
        ("filter_uid_lo", FILTER_UID_ADDRESS),
        ("filter_uid_hi", FILTER_UID_ADDRESS + 4),
    ]
};
const fn slot_address(slot: u8) -> u16 {
    match eeprom_3h::location(eeprom_3h::Slot(slot)) {
        Some(at) => at.address(),
        None => panic!("slot outside the v17 table"),
    }
}
/// Words the EEPROM holds, and words the firmware wants it to hold.
static STORED: [AtomicU32; CELL_COUNT] = [const { AtomicU32::new(0) }; CELL_COUNT];
static TARGET: [AtomicU32; CELL_COUNT] = [const { AtomicU32::new(0) }; CELL_COUNT];
static SAVE: embassy_sync::signal::Signal<
    embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
    (),
> = embassy_sync::signal::Signal::new();
/// Write attempts per value before waiting for the next pass.
const WRITE_ATTEMPTS: u8 = 3;
/// Reads back after a write, 2 ms apart: the device programs for at most 5 ms and does not
/// answer meanwhile.
const READBACK_POLLS: u8 = 10;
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
    let lo = value(Cell::FILTER_UID_LO)?.to_le_bytes();
    let hi = value(Cell::FILTER_UID_HI)?.to_le_bytes();
    (u32::from(hi[3]) == FILTER_UID_TAG)
        .then_some([lo[0], lo[1], lo[2], lo[3], hi[0], hi[1], hi[2]])
}

/// Remember `uid` as the filter `FILTER_USE` belongs to.
pub fn save_filter_uid(uid: [u8; 7]) {
    want(
        Cell::FILTER_UID_LO,
        u32::from_le_bytes([uid[0], uid[1], uid[2], uid[3]]),
    );
    want(
        Cell::FILTER_UID_HI,
        u32::from_le_bytes([uid[4], uid[5], uid[6], FILTER_UID_TAG as u8]),
    );
}

/// Add `seconds` to `USE_TIME`, as v17 adds 300 every 300 running passes (`0x0800F344`).
pub fn add_use_time(seconds: u32) {
    add(Cell::USE_TIME, seconds);
}

/// Add to a counter cell, saturating.
pub fn add(cell: Cell, amount: u32) {
    if let Some(target) = TARGET.get(cell.0) {
        let _ = target.try_update(Ordering::Relaxed, Ordering::Relaxed, |t| {
            Some(t.saturating_add(amount))
        });
        SAVE.signal(());
    }
}

/// Ask for `cell` to hold `value`. The newest value wins; it is written once a recognised
/// image is loaded and writes are allowed.
pub fn want(cell: Cell, value: u32) {
    if let Some(target) = TARGET.get(cell.0)
        && target.swap(value, Ordering::Relaxed) != value
    {
        SAVE.signal(());
    }
}

/// The value `cell` will hold: the stored word, or a newer wanted one. `None` unless a
/// recognised image was read.
pub fn value(cell: Cell) -> Option<u32> {
    (state() == NvState::Recognised)
        .then(|| TARGET.get(cell.0).map(|t| t.load(Ordering::Relaxed)))
        .flatten()
}

fn writes_allowed() -> bool {
    state() == NvState::Recognised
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
        for (index, (name, address)) in CELLS.iter().enumerate() {
            let (Some(target), Some(stored)) = (TARGET.get(index), STORED.get(index)) else {
                continue;
            };
            let value = target.load(Ordering::Relaxed);
            if value == stored.load(Ordering::Relaxed) {
                continue;
            }
            if !writes_allowed() {
                if !held_logged {
                    defmt::info!("nv: write held: no recognised image");
                    held_logged = true;
                }
                break;
            }
            if write_word(bus, usize::from(*address), value).await {
                stored.store(value, Ordering::Relaxed);
                defmt::info!("nv: {} = {} written", name, value);
            } else {
                defmt::warn!("nv: {} write failed", name);
            }
        }
    }
}

/// Write one little-endian word and read it back.
async fn write_word<B: embedded_hal_async::i2c::I2c>(
    bus: &mut B,
    start: usize,
    value: u32,
) -> bool {
    let bytes = value.to_le_bytes();
    for _ in 0..WRITE_ATTEMPTS {
        if EEPROM.write_page(bus, start, &bytes).await.is_err() {
            embassy_time::Timer::after_millis(2).await;
            continue;
        }
        for _ in 0..READBACK_POLLS {
            embassy_time::Timer::after_millis(2).await;
            let mut back = [0u8; 4];
            if EEPROM.read(bus, start, &mut back).await.is_ok() {
                if back == bytes {
                    return true;
                }
                break;
            }
        }
    }
    false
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

fn read_word(image: &[u8; eeprom_3h::SIZE], range: core::ops::Range<usize>) -> Option<u32> {
    let bytes: [u8; 4] = image.get(range)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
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
        match EEPROM.load_verified(bus, &mut *image).await {
            Ok(()) => {
                let recognised = image.get(0x20..0x2f) == Some(eeprom_3h::MODEL_MARKER.as_slice())
                    && image.get(0x2f) == Some(&0);
                result = if recognised {
                    for (index, (_, address)) in CELLS.iter().enumerate() {
                        let start = usize::from(*address);
                        let word = read_word(image, start..start.saturating_add(4));
                        if let (Some(word), Some(stored), Some(target)) =
                            (word, STORED.get(index), TARGET.get(index))
                        {
                            stored.store(word, Ordering::Relaxed);
                            target.store(word, Ordering::Relaxed);
                        }
                    }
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
