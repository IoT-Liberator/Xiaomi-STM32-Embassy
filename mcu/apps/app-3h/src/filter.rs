//! Counts weighted running time: each running second wears the filter by the PM2.5 class of
//! the latest reading, as v17 does; stopped time does not count. The recognised EEPROM image
//! supplies the starting values and the "good" threshold; a filter tag seen for the first time
//! since start replaces the use with the value stored on the tag, as v17 does (`0x0800CE28`),
//! and the use is written back to that tag (`rfid.rs`). The use goes to the EEPROM every
//! [`SAVE_PASSES`] running seconds and at once after a reset (`nv.rs`), as v17 does.
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use embassy_time::{Duration, Ticker, Timer};
use purifier_core::{FilterAccount, FilterLife, Wear, WearBands, curve};

const VALID: u32 = 1 << 31;
/// Running seconds between EEPROM saves and tag checks (v17 `0x0800F274`: every 300 passes).
pub const SAVE_PASSES: u32 = 300;
static LIFE: AtomicU32 = AtomicU32::new(0);
static RESET: AtomicBool = AtomicBool::new(false);
/// Filter use set over MIIO 9:2, weighted seconds; taken when [`SET_USE_PENDING`] is set.
static SET_USE: AtomicU32 = AtomicU32::new(0);
static SET_USE_PENDING: AtomicBool = AtomicBool::new(false);
/// Filter lifetime set over MIIO 9:1, hours; 0 = no change.
static SET_MAX: AtomicU32 = AtomicU32::new(0);
/// Latest PM2.5 value the control loop used, with [`VALID`] set when there is one.
static PM: AtomicU32 = AtomicU32::new(0);

/// The PM2.5 value of this control tick, for the wear of the coming seconds.
pub fn note_pm(pm25: Option<u16>) {
    PM.store(pm25.map_or(0, |v| VALID | u32::from(v)), Ordering::Relaxed);
}

fn latest_pm() -> Option<u16> {
    let value = PM.load(Ordering::Relaxed);
    if value & VALID == 0 {
        None
    } else {
        u16::try_from(value & 0xFFFF).ok()
    }
}

/// The wear bands of this unit: the stock PM2.5 limits with the EEPROM "good" threshold.
fn bands() -> WearBands {
    let [_, b1, b2, b3, b4, b5] =
        curve::anchor_x(crate::nv::curve_words().map(|(threshold, _)| threshold));
    WearBands::from_thresholds([b1, b2, b3, b4, b5]).unwrap_or(STOCK_BANDS)
}

const STOCK_BANDS: WearBands = match WearBands::from_thresholds(board_3h::STOCK_PM25_BANDS) {
    Some(bands) => bands,
    None => panic!("stock PM2.5 bands"),
};

/// New filter: life back to 100 % at the next second, saved to the EEPROM and to the tag.
pub fn reset() {
    RESET.store(true, Ordering::Relaxed);
}

/// Set the filter use (MIIO 9:2, v17 `0x0801223C`): saved to the EEPROM and to the tag.
pub fn set_use(weighted_s: u32) {
    SET_USE.store(weighted_s, Ordering::Relaxed);
    SET_USE_PENDING.store(true, Ordering::Release);
}

/// Set the filter lifetime in hours (MIIO 9:1); the EEPROM write is the caller's.
pub fn set_max_hours(hours: u32) {
    SET_MAX.store(hours, Ordering::Relaxed);
}

/// Latest filter life, or unknown until a recognised image has been read.
pub fn life() -> Option<FilterLife> {
    let value = LIFE.load(Ordering::Relaxed);
    if value & VALID == 0 {
        None
    } else {
        let [low, high, life_pct, _] = value.to_le_bytes();
        Some(FilterLife {
            life_pct,
            used_hours: u16::from_le_bytes([low, high]),
        })
    }
}

fn publish(life: FilterLife) {
    let value = VALID | (u32::from(life.life_pct) << 16) | u32::from(life.used_hours);
    if LIFE.swap(value, Ordering::Relaxed) != value {
        defmt::info!(
            "filter: used={} h life={} %",
            life.used_hours,
            life.life_pct
        );
        crate::status::wake();
    }
}

/// v17 `0x0800F358`..`0x0800F37A`, every [`SAVE_PASSES`] running seconds: the purified volume
/// grows by the clean air delivery of the speed the fan is asked for (nothing at a speed outside
/// the stock list), and the PM2.5 reading joins the AQI mean (13:2, 13:3).
fn add_statistics() {
    use link_service::stock::{FAVORITE_RPM, Stock};
    let hz = u32::from(crate::DEMAND_HZ.load(Ordering::Relaxed));
    // The speed list is in rpm, four per hertz, rounded down to the clock (390 rpm -> 97 Hz).
    let rpm = FAVORITE_RPM
        .iter()
        .copied()
        .find(|rpm| rpm / u32::from(board_3h::RPM_PER_HZ) == hz)
        .unwrap_or(0);
    crate::nv::add(
        crate::nv::Cell::PURIFY_VOLUME,
        Stock::volume_for(SAVE_PASSES, rpm),
    );
    crate::nv::add(crate::nv::Cell::AQI_SUM, latest_pm().map_or(0, u32::from));
    crate::nv::add(crate::nv::Cell::AQI_SAMPLES, 1);
}

/// Seed the account at startup and count each second of applied fan drive.
#[embassy_executor::task]
pub async fn filter_task() {
    while crate::nv::state() == crate::nv::NvState::Pending {
        Timer::after_millis(100).await;
    }
    let Some((used, max)) = crate::nv::filter_seed() else {
        return;
    };
    let used = if cfg!(feature = "mutant-filter-seed-ignored") {
        0
    } else {
        used
    };
    let mut account = FilterAccount::from_stored(used, max);
    publish(account.life());
    let mut ticker = Ticker::every(Duration::from_secs(1));
    // v17 keeps the last tag UID in RAM only, so the first tag after a start is always new.
    let mut last_uid: Option<[u8; 7]> = None;
    // The tag whose stored use seeded the account; only that tag is written back.
    let mut seeded_by: Option<[u8; 7]> = None;
    let mut passes = 0u32;
    loop {
        ticker.next().await;
        if let Some(tag) = crate::rfid::TAG.try_take()
            && last_uid != Some(tag.uid)
        {
            last_uid = Some(tag.uid);
            seeded_by = None;
            if let Some(used) = tag.use_s {
                // The EEPROM remembers which filter its use belongs to. A different filter
                // brings its own use, as in v17 (`0x0800D04A`). For the same filter, or the
                // first tag after v17 (which keeps no UID), the tag counts only when it is not
                // behind the EEPROM: v17 may not have updated it (owner, 2026-12-05: a filter
                // at 56 % came back at 99 %), and the EEPROM is then written to the tag.
                let known = crate::nv::filter_uid();
                let other_filter = known.is_some_and(|uid| uid != tag.uid);
                if other_filter || used >= account.stored_use() {
                    defmt::info!(
                        "filter: tag use {} s taken (other filter: {})",
                        used,
                        other_filter
                    );
                    account = FilterAccount::from_stored(used, u32::from(account.max_hours()));
                    // v17 stores the tag's value through the EEPROM setter at once.
                    crate::nv::save_filter_use(account.stored_use());
                } else {
                    defmt::warn!(
                        "filter: tag use {} s is behind the EEPROM ({} s); keeping the EEPROM",
                        used,
                        account.stored_use()
                    );
                }
                crate::nv::save_filter_uid(tag.uid);
                seeded_by = Some(tag.uid);
            }
        }
        if RESET.swap(false, Ordering::Relaxed) {
            defmt::info!("filter: reset");
            account = FilterAccount::from_stored(0, u32::from(account.max_hours()));
            passes = 0;
            crate::nv::save_filter_use(0);
            if let Some(uid) = seeded_by {
                crate::rfid::note_use(uid, 0);
                crate::rfid::write_now();
            }
        }
        if SET_USE_PENDING.swap(false, Ordering::Acquire) {
            let used = SET_USE.load(Ordering::Relaxed);
            defmt::info!("filter: use set to {} s", used);
            account = FilterAccount::from_stored(used, u32::from(account.max_hours()));
            crate::nv::save_filter_use(used);
            if let Some(uid) = seeded_by {
                crate::rfid::note_use(uid, used);
                crate::rfid::write_now();
            }
        }
        let max = SET_MAX.swap(0, Ordering::Relaxed);
        if max != 0 {
            account = FilterAccount::from_stored(account.stored_use(), max);
        }
        let running = crate::APPLIED_HZ.load(Ordering::Relaxed) > 0;
        // The "good" threshold can change over MIIO (13:6).
        let mut wear = bands().classify(running, latest_pm());
        if cfg!(feature = "mutant-filter-counts-stopped") && wear.is_none() {
            wear = Some(Wear::Light);
        }
        if cfg!(feature = "mutant-filter-flat-wear") && wear.is_some() {
            wear = Some(Wear::Light);
        }
        if let Some(wear) = wear {
            account.second(wear);
            passes = passes.saturating_add(1);
            if passes >= SAVE_PASSES {
                // v17 `0x0800F336`..`0x0800F478`: running time, then the tag check (write-back)
                // and the EEPROM save of the use.
                passes = 0;
                crate::nv::add_use_time(SAVE_PASSES);
                add_statistics();
                crate::nv::save_filter_use(account.stored_use());
                crate::rfid::write_now();
            }
        }
        if let Some(uid) = seeded_by {
            crate::rfid::note_use(uid, account.stored_use());
        }
        publish(account.life());
    }
}
