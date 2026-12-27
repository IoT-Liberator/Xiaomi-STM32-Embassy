//! Commit the 3H filter use and identity across their two EEPROM pages.
use super::{Codec, Storage, Sync};
use crate::layout::{
    Layout,
    mb3::{
        Cell, FILTER_ID_RECORD, FilterId, filter_id_state, filter_id_words, unconfirmed_filter_id,
    },
};
use core::sync::atomic::Ordering;
use embedded_hal_async::{delay::DelayNs, i2c::I2c};

const USE: usize = Cell::FILTER_USE.index();
const FILTER_ID_LO: usize = Cell::FILTER_ID_LO.index();
const FILTER_ID_HI: usize = Cell::FILTER_ID_HI.index();

pub(super) const FIELDS: [usize; 3] = [USE, FILTER_ID_LO, FILTER_ID_HI];

impl Storage<Layout, { Cell::COUNT }> {
    fn filter_words(&self) -> [u32; 2] {
        FILTER_ID_RECORD.map(|index| self.confirmed[index].load(Ordering::Relaxed))
    }

    /// The identity restored from the last verified bytes of a 3H EEPROM.
    #[must_use]
    pub fn filter_id(&self) -> Option<FilterId> {
        (self.recognised.load(Ordering::Acquire)
            && self.codec.record(FILTER_ID_LO) == Some(FILTER_ID_RECORD.as_slice()))
        .then(|| filter_id_state(self.filter_words()))
    }

    /// Store the filter use with its optional identity. The bus owner is the only
    /// caller. If an association changes, each phase must read back before the
    /// next one starts. A committed filter ID is always in the original 3H format.
    pub async fn persist_filter_use<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        filter_id: Option<[u8; 7]>,
        used: u32,
    ) -> bool {
        let Some(previous) = self.filter_id() else {
            return false;
        };
        let Some(filter_id) = filter_id else {
            if previous == FilterId::Interrupted
                || self.unverified[FILTER_ID_LO].load(Ordering::Relaxed)
            {
                return false;
            }
            return self.write_use(bus, delay, used).await;
        };
        if previous == FilterId::Known(filter_id)
            && !self.unverified[FILTER_ID_LO].load(Ordering::Relaxed)
        {
            return self.write_use(bus, delay, used).await;
        }

        let next = filter_id_words(filter_id);
        // Change only the validity byte first. Once invalid, write the filter ID
        // and use. The final write changes only the validity byte again.
        self.write_filter_id(bus, delay, unconfirmed_filter_id(self.filter_words()))
            .await
            && self
                .write_filter_id(bus, delay, unconfirmed_filter_id(next))
                .await
            && self.write_use(bus, delay, used).await
            && self.write_filter_id(bus, delay, next).await
    }

    async fn write_filter_id<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        words: [u32; 2],
    ) -> bool {
        for (index, word) in FILTER_ID_RECORD.into_iter().zip(words) {
            self.want(index, word);
        }
        verified(self.sync_field(FILTER_ID_LO, bus, delay).await)
    }

    async fn write_use<B: I2c, D: DelayNs>(&self, bus: &mut B, delay: &mut D, used: u32) -> bool {
        self.want(USE, used);
        verified(self.sync_field(USE, bus, delay).await)
    }
}

fn verified(outcome: Option<(&'static str, Sync)>) -> bool {
    matches!(outcome, None | Some((_, Sync::Saved(_))))
}
