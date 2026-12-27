//! Each running second wears the filter by the PM2.5 class of the latest reading.
//! A readable replacement UID brings its own use. For the same UID, or a stock
//! EEPROM without a saved UID, keep the newer of the EEPROM and tag counters.
//! An erased use word supplies no reading. A tag or explicit reset can initialise it.
//! After an interrupted reassignment, recover from a complete tag read.
//! Only the associated tag receives write-back. Early saves follow explicit
//! changes or replacement; routine saves occur every [`SAVE_PASSES`] running seconds.
use crate::storage::eeprom::{self, FilterId};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use embassy_time::{Duration, Ticker, Timer};
use purifier_core::{FilterLife, Wear, WearBands, curve};
use purifier_sensors::filter::{Accounting, accept_replacement_or_newer};

const VALID: u32 = 1 << 31;
/// Running seconds between EEPROM saves and tag checks (v17: every 300 passes).
pub const SAVE_PASSES: u32 = 300;
static LIFE: AtomicU32 = AtomicU32::new(0);
static RESET: AtomicBool = AtomicBool::new(false);
/// Filter use requested over MIIO 9:2, paired with the currently readable tag.
type RequestedUse = Option<([u8; 7], u32)>;
static SET_USE: embassy_sync::blocking_mutex::CriticalSectionMutex<core::cell::Cell<RequestedUse>> =
    embassy_sync::blocking_mutex::CriticalSectionMutex::new(core::cell::Cell::new(None));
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
    let [_, b1, b2, b3, b4, b5] = curve::anchor_x(crate::storage::eeprom::value(
        crate::storage::eeprom::Cell::AQI_GOOD,
    ));
    WearBands::from_thresholds([b1, b2, b3, b4, b5]).unwrap_or(STOCK_BANDS)
}

const STOCK_BANDS: WearBands = match WearBands::from_thresholds(purifier_boards::STOCK_PM25_BANDS) {
    Some(bands) => bands,
    None => panic!("stock PM2.5 bands"),
};

/// New filter: life back to 100 % at the next second, saved to the EEPROM and to the tag.
pub fn reset() {
    RESET.store(true, Ordering::Relaxed);
}

/// Set the filter use (MIIO 9:2): saved to the EEPROM and to the tag.
pub fn set_use(weighted_s: u32) {
    if let Some(tag) = crate::storage::tag_task::latest() {
        SET_USE.lock(|request| request.set(Some((tag.uid, weighted_s))));
    }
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

/// As in v17, every [`SAVE_PASSES`] running seconds: the purified volume
/// grows by the clean air delivery of the speed the fan is asked for (nothing at a speed outside
/// the stock list), and the PM2.5 reading joins the AQI mean (13:2, 13:3).
fn volume(seconds: u32, hz: u32) -> u32 {
    use link_service::eeprom_values::{EepromValues, FAVORITE_RPM};
    // The speed list is in rpm, four per hertz, rounded down to the clock (390 rpm -> 97 Hz).
    let rpm = FAVORITE_RPM
        .iter()
        .copied()
        .find(|rpm| rpm / u32::from(purifier_boards::RPM_PER_HZ) == hz)
        .unwrap_or(0);
    EepromValues::volume_for(seconds, rpm)
}

/// Seed the account at startup and count each second of applied fan drive.
#[embassy_executor::task]
pub async fn filter_task() {
    while crate::storage::eeprom::state() == crate::storage::eeprom::NvState::Pending {
        Timer::after_millis(100).await;
    }
    let Some((used, max)) = crate::storage::eeprom::filter_seed() else {
        return;
    };
    let mut recovering = eeprom::filter_id() == FilterId::Interrupted;
    // A valid model marker does not imply the counter has been written.
    // Never report an erased word as a spent filter or copy it to a new tag.
    let mut use_known = !recovering && used != u32::MAX;
    let mut account = Accounting::<SAVE_PASSES>::from_stored(if use_known { used } else { 0 }, max);
    if use_known {
        publish(account.life());
    }
    let mut ticker = Ticker::every(Duration::from_secs(1));
    loop {
        ticker.next().await;
        if let Some(tag) = crate::storage::tag_task::TAG.try_take()
            && let Some(decision) = account.reconcile(
                tag,
                match eeprom::filter_id() {
                    FilterId::Known(filter_id) => Some(filter_id),
                    FilterId::Interrupted | FilterId::Unset => None,
                },
                |other, tag, stored| !use_known || accept_replacement_or_newer(other, tag, stored),
            )
        {
            if decision.adopted {
                defmt::info!(
                    "filter: tag use {} s taken (other filter: {})",
                    decision.tag_s,
                    decision.other_filter
                );
            } else {
                defmt::warn!(
                    "filter: tag use {} s is behind the EEPROM ({} s); keeping the EEPROM",
                    decision.tag_s,
                    account.stored_use()
                );
            }
            eeprom::save_filter(tag.uid, decision.adopted.then(|| account.stored_use()));
            recovering = false;
            use_known = true;
        }
        if recovering {
            continue;
        }
        let mut write_now = false;
        if RESET.swap(false, Ordering::Relaxed) {
            defmt::info!("filter: reset");
            account.reset();
            use_known = true;
            crate::storage::eeprom::save_filter_use(0);
            write_now = account.write_back().is_some();
        }
        if let Some((filter_id, used)) = SET_USE.lock(core::cell::Cell::take)
            && crate::storage::tag_task::latest().is_some_and(|tag| tag.uid == filter_id)
            && account
                .write_back()
                .is_some_and(|(active, _)| active == filter_id)
        {
            defmt::info!("filter: use set to {} s", used);
            account.set_use(used);
            crate::storage::eeprom::save_filter_use(used);
            write_now = true;
        }
        let max = SET_MAX.swap(0, Ordering::Relaxed);
        if max != 0 {
            account.set_max_hours(max);
        }
        let running = crate::motor::APPLIED_HZ.load(Ordering::Relaxed) > 0;
        // The "good" threshold can change over MIIO (13:6).
        let pm25 = latest_pm();
        let wear = bands().classify(running, pm25);
        let demand = u32::from(
            crate::motor::DEMAND_RPM.load(Ordering::Relaxed) / purifier_boards::RPM_PER_HZ,
        );
        if let Some(stats) = account.tick(wear.map(Wear::half_seconds), pm25, demand, volume) {
            // As v17 after 300 running passes.
            crate::storage::eeprom::add_use_time(stats.running_s);
            crate::storage::eeprom::add(crate::storage::eeprom::Cell::PURIFY_VOLUME, stats.volume);
            crate::storage::eeprom::add(crate::storage::eeprom::Cell::AQI_SUM, stats.aqi);
            crate::storage::eeprom::add(crate::storage::eeprom::Cell::AQI_SAMPLES, 1);
            if use_known {
                crate::storage::eeprom::save_filter_use(account.stored_use());
            }
            // This also retries a missing tag. Only an associated tag can be written.
            write_now = true;
        }
        crate::storage::tag_task::note_use(account.write_back());
        if write_now {
            crate::storage::tag_task::write_now();
        }
        if use_known {
            publish(account.life());
        }
    }
}
