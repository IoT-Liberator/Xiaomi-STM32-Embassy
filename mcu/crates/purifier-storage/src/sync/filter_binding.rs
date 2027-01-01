//! Commit the filter wear counter and tag identity across two EEPROM pages.
//! The bus writer is in apps/purifier/src/storage/eeprom.rs. Its
//! eeprom/filter_queue.rs hands the record to persist_filter_use below.
//! See ../sync.rs for flush_next and the write_verified readback.
use super::{Storage, Sync};
use crate::layout::{
    Layout,
    full_records::{
        Cell, FILTER_ID_RECORD, FilterId, filter_id_state, filter_id_words, unconfirmed_filter_id,
    },
};
use core::sync::atomic::Ordering;
use embedded_hal_async::{delay::DelayNs, i2c::I2c};

const USE: usize = Cell::FILTER_USE.index();
const FILTER_ID_LO: usize = Cell::FILTER_ID_LO.index();

impl<const N: usize> Storage<Layout, N> {
    fn filter_words(&self) -> Option<[u32; 2]> {
        if !self.recognised.load(Ordering::Acquire) || !self.codec.mirrors_filter() {
            return None;
        }
        let [lo, hi] = FILTER_ID_RECORD;
        Some([
            self.confirmed.get(lo)?.load(Ordering::Relaxed),
            self.confirmed.get(hi)?.load(Ordering::Relaxed),
        ])
    }

    fn stage_id(&self, words: [u32; 2]) -> usize {
        for (index, word) in FILTER_ID_RECORD.into_iter().zip(words) {
            self.set_target(index, word);
        }
        FILTER_ID_LO
    }

    /// The identity restored from the last verified mirror, when present.
    #[must_use]
    pub fn filter_id(&self) -> Option<FilterId> {
        self.filter_words().map(filter_id_state)
    }

    /// Store the filter use with its optional identity. The bus owner is the only
    /// caller. If an association changes, each phase must read back before the
    /// next one starts. Only the final phase writes a valid filter ID.
    pub async fn persist_filter_use<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        filter_id: Option<[u8; 7]>,
        used: u32,
    ) -> bool {
        let Some(words) = self.filter_words() else {
            return false;
        };
        let previous = filter_id_state(words);
        let uncertain = self.unverified[FILTER_ID_LO].load(Ordering::Relaxed);
        if filter_id.is_none() && (previous == FilterId::Interrupted || uncertain) {
            return false;
        }
        let replacement = filter_id
            .filter(|&uid| uncertain || previous != FilterId::Known(uid))
            .map(filter_id_words);

        // A replacement invalidates the old ID before touching either page.
        // Leave the new ID invalid until the counter reads back correctly.
        // An unchanged association only needs the counter step.
        use Step::*;
        let next = replacement.unwrap_or(words);
        for phase in [Invalidate, Prepare, StoreUse, Commit] {
            let slot = match phase {
                StoreUse => {
                    self.set_target(USE, used);
                    USE
                }
                _ if replacement.is_none() => continue,
                Invalidate => self.stage_id(unconfirmed_filter_id(words)),
                Prepare => self.stage_id(unconfirmed_filter_id(next)),
                Commit => self.stage_id(next),
            };
            if !verified(self.sync_field(slot, bus, delay).await) {
                return false;
            }
        }
        true
    }
}

enum Step {
    Invalidate,
    Prepare,
    StoreUse,
    Commit,
}

fn verified(outcome: Option<(usize, Sync)>) -> bool {
    matches!(outcome, None | Some((_, Sync::Saved(_))))
}
