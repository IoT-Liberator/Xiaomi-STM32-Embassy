//! Commit the 3H filter use and identity across their two EEPROM pages.
use super::{Codec, Storage, Sync};
use crate::layout::{
    Layout,
    mb3::{Cell, FILTER_UID_RECORD, FilterUid, filter_uid_state, uid_words, unconfirmed_uid},
};
use core::sync::atomic::Ordering;
use embedded_hal_async::{delay::DelayNs, i2c::I2c};

const USE: usize = Cell::FILTER_USE.index();
const UID_LO: usize = Cell::FILTER_UID_LO.index();
const UID_HI: usize = Cell::FILTER_UID_HI.index();

impl Storage<Layout, { Cell::COUNT }> {
    fn filter_words(&self) -> [u32; 2] {
        FILTER_UID_RECORD.map(|index| self.confirmed[index].load(Ordering::Relaxed))
    }

    /// The identity restored from the last verified bytes of a 3H EEPROM.
    #[must_use]
    pub fn filter_uid(&self) -> Option<FilterUid> {
        (self.recognised.load(Ordering::Acquire)
            && self.codec.record(UID_LO) == Some(FILTER_UID_RECORD.as_slice()))
        .then(|| filter_uid_state(self.filter_words()))
    }

    /// Flush unrelated settings independently of a failed filter write.
    pub async fn flush_mb3_settings<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        report: impl FnMut(&'static str, Sync),
    ) {
        self.flush_except(bus, delay, &[USE, UID_LO, UID_HI], report)
            .await;
    }

    /// Store the filter use with its optional identity. The bus owner is the only
    /// caller. If an association changes, each phase must read back before the
    /// next one starts. A committed UID is always in the original 3H format.
    pub async fn persist_filter_use<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        uid: Option<[u8; 7]>,
        used: u32,
    ) -> bool {
        let Some(previous) = self.filter_uid() else {
            return false;
        };
        let Some(uid) = uid else {
            if previous == FilterUid::Interrupted || self.unverified[UID_LO].load(Ordering::Relaxed)
            {
                return false;
            }
            return self.write_use(bus, delay, used).await;
        };
        if previous == FilterUid::Known(uid) && !self.unverified[UID_LO].load(Ordering::Relaxed) {
            return self.write_use(bus, delay, used).await;
        }

        let next = uid_words(uid);
        // Change only the validity byte first. Once invalid, write the UID
        // and use. The final write changes only the validity byte again.
        self.write_uid(bus, delay, unconfirmed_uid(self.filter_words()))
            .await
            && self.write_uid(bus, delay, unconfirmed_uid(next)).await
            && self.write_use(bus, delay, used).await
            && self.write_uid(bus, delay, next).await
    }

    async fn write_uid<B: I2c, D: DelayNs>(
        &self,
        bus: &mut B,
        delay: &mut D,
        words: [u32; 2],
    ) -> bool {
        for (index, word) in FILTER_UID_RECORD.into_iter().zip(words) {
            self.want(index, word);
        }
        verified(self.sync_field(UID_LO, bus, delay).await)
    }

    async fn write_use<B: I2c, D: DelayNs>(&self, bus: &mut B, delay: &mut D, used: u32) -> bool {
        self.want(USE, used);
        verified(self.sync_field(USE, bus, delay).await)
    }
}

fn verified(outcome: Option<(&'static str, Sync)>) -> bool {
    matches!(outcome, None | Some((_, Sync::Saved(_))))
}
