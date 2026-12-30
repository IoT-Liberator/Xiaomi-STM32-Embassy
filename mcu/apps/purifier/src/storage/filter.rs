//! Each running second uses the same local air band as the other filter counters.
//! A readable replacement UID brings its own use. For the same UID, or a stock
//! EEPROM without a saved UID, keep the newer of the EEPROM and tag counters.
//! An erased use word supplies no reading. A tag or explicit reset can initialise it.
//! After an interrupted reassignment, recover from a complete tag read.
//! Only the associated tag receives write-back. Early saves follow explicit
//! changes or replacement; routine saves occur every [`SAVE_PASSES`] running seconds.
use crate::storage::eeprom::{self, FilterId};
use core::sync::atomic::{AtomicU32, Ordering};
use embassy_time::{Duration, Ticker, Timer};
use purifier_core::{FilterLife, Wear};
use purifier_sensors::filter::{Accounting, accept_replacement_or_newer};
use purifier_sensors::rfid::WriteIntent;

const VALID: u32 = 1 << 31;
/// Running seconds between EEPROM saves and tag checks (v17: every 300 passes).
pub const SAVE_PASSES: u32 = 300;
static LIFE: AtomicU32 = AtomicU32::new(0);
/// Capture the filter selected when the operator issued the command.
#[derive(Clone, Copy)]
enum UsageCommand {
    Reset(Option<[u8; 7]>),
    Set([u8; 7], u32),
}
static COMMAND: embassy_sync::blocking_mutex::CriticalSectionMutex<
    core::cell::Cell<Option<UsageCommand>>,
> = embassy_sync::blocking_mutex::CriticalSectionMutex::new(core::cell::Cell::new(None));
/// Filter lifetime set over MIIO 9:1, hours; 0 = no change.
static SET_MAX: AtomicU32 = AtomicU32::new(0);
/// Publish PM2.5 for statistics and the common local wear band atomically.
/// Bits 16..18 encode bands 0..5 plus one, leaving zero for missing data.
static PM: AtomicU32 = AtomicU32::new(0);

/// An external room can influence Auto but cannot wear the local filter.
pub fn note_air(air: purifier_core::profile::AirSample) {
    let mass = air.pm25.map_or(0, |v| VALID | u32::from(v));
    let band = air.band().map_or(0, |v| u32::from(v) + 1);
    PM.store(mass | (band << 16), Ordering::Relaxed);
}

fn latest_air() -> (Option<u16>, Option<u8>) {
    let value = PM.load(Ordering::Relaxed);
    let mass = (value & VALID != 0).then_some(value as u16);
    let band = (((value >> 16) & 7) as u8).checked_sub(1);
    (mass, band)
}

/// New filter: life back to 100 % at the next second, saved to the EEPROM and to the tag.
pub fn reset() {
    let current = super::tag_task::latest().map(|tag| tag.uid);
    COMMAND.lock(|slot| slot.set(Some(UsageCommand::Reset(current))));
}

/// Set the filter use (MIIO 9:2): saved to the EEPROM and to the tag.
pub fn set_use(weighted_s: u32) {
    if let Some(tag) = crate::storage::tag_task::latest() {
        COMMAND.lock(|slot| slot.set(Some(UsageCommand::Set(tag.uid, weighted_s))));
    }
}

/// A door edge ends the interval in which the tag was selected, even when
/// the same UID returns before the next accounting tick.
pub(super) fn cancel_tag_command() {
    COMMAND.lock(|slot| {
        if !matches!(slot.get(), Some(UsageCommand::Reset(None))) {
            slot.set(None);
        }
    });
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

/// Preserve each calibrated level's exact delivery despite clock quantization.
/// Continuous Auto can also land between levels, where the profile interpolates.
fn volume(seconds: u32, hz: u32) -> u32 {
    use link_service::eeprom_values::{EepromValues, FAVORITE_RPM};
    // The speed list is in rpm, four per hertz, rounded down to the clock (390 rpm -> 97 Hz).
    let rpm = FAVORITE_RPM
        .iter()
        .copied()
        .find(|rpm| rpm / u32::from(purifier_boards::RPM_PER_HZ) == hz)
        .unwrap_or_else(|| hz.saturating_mul(u32::from(purifier_boards::RPM_PER_HZ)));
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
        let mut explicit = false;
        if let Some(command) = COMMAND.lock(core::cell::Cell::take) {
            let current = super::tag_task::latest().map(|tag| tag.uid);
            let active = account.write_back().map(|(id, _)| id);
            match command {
                UsageCommand::Reset(id) if id == current && (id.is_none() || id == active) => {
                    defmt::info!("filter: reset");
                    account.reset();
                    use_known = true;
                    crate::storage::eeprom::save_filter_use(0);
                    explicit = id.is_some();
                }
                UsageCommand::Set(id, used) if Some(id) == current && current == active => {
                    defmt::info!("filter: use set to {} s", used);
                    account.set_use(used);
                    crate::storage::eeprom::save_filter_use(used);
                    explicit = true;
                }
                _ => {}
            }
        }
        let max = SET_MAX.swap(0, Ordering::Relaxed);
        if max != 0 {
            account.set_max_hours(max);
        }
        let running = crate::motor::APPLIED_HZ.load(Ordering::Relaxed) > 0;
        let (pm25, band) = latest_air();
        let wear = Wear::from_band(running, band);
        let demand = u32::from(
            crate::motor::DEMAND_RPM.load(Ordering::Relaxed) / purifier_boards::RPM_PER_HZ,
        );
        let mut write_now = explicit;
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
        if write_now {
            let intent = if explicit {
                WriteIntent::Explicit
            } else {
                WriteIntent::Checkpoint
            };
            crate::storage::tag_task::write_now(account.write_back(), intent);
        }
        if use_known {
            publish(account.life());
        }
    }
}
