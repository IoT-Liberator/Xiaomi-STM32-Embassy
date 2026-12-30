//! One pending EEPROM write. A tag change replaces the entire (UID, use)
//! request. A pending reset for the previous tag cannot follow the new UID.
//! The ordered page transaction lives in purifier-storage/src/sync/filter_binding.rs.
use super::{Cell, FilterId, MIRROR, SAVE, SETTINGS, v17_value};
use embassy_sync::blocking_mutex::CriticalSectionMutex;

#[derive(Clone, Copy, PartialEq, Eq)]
struct FilterRequest {
    filter_id: Option<[u8; 7]>,
    used: Option<u32>,
}

static FILTER: CriticalSectionMutex<core::cell::Cell<FilterRequest>> =
    CriticalSectionMutex::new(core::cell::Cell::new(FilterRequest {
        filter_id: None,
        used: None,
    }));

/// Weighted seconds and maximum hours from the recognised boot image.
pub fn filter_seed() -> Option<(u32, u32)> {
    if !MIRROR {
        return None;
    }
    Some((v17_value(Cell::FILTER_USE)?, v17_value(Cell::FILTER_MAX)?))
}

/// Identity of the running account, or the state recovered at boot.
pub fn filter_id() -> FilterId {
    FILTER.lock(|request| request.get().filter_id).map_or_else(
        || SETTINGS.filter_id().unwrap_or(FilterId::Unset),
        FilterId::Known,
    )
}

/// Submit the reconciled counter, including a newer value retained from
/// the original EEPROM. Never borrow a pending value from another filter.
pub fn save_filter(filter_id: [u8; 7], used: u32) {
    if !MIRROR {
        return;
    }
    FILTER.lock(|request| {
        request.set(FilterRequest {
            filter_id: Some(filter_id),
            used: Some(used),
        });
    });
    SAVE.signal(());
}

/// Update the active account. An original EEPROM can have use without a UID.
pub fn save_filter_use(used: u32) {
    if !MIRROR {
        return;
    }
    FILTER.lock(|request| {
        request.set(FilterRequest {
            used: Some(used),
            ..request.get()
        })
    });
    SAVE.signal(());
}

pub(super) async fn flush(bus: &mut impl embedded_hal_async::i2c::I2c) {
    let pending = FILTER.lock(core::cell::Cell::get);
    let Some(used) = pending.used else {
        return;
    };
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
