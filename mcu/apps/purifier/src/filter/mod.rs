//! Filter wear and reporting. Both drive paths use
//! `WearClock::charge` in `crates/purifier-core/src/filter.rs` to charge
//! only applied drive.
//!
//! With a reader, `storage/tag_task.rs` passes observations to `tag.rs`.
//! `TagAccount` in `account.rs` reconciles the UID and use. The control
//! pass below applies any authorized adjustment, charges wear, and publishes
//! the result for display and radio. `storage/tag_task.rs` owns tag writes.
//! On boards with a mirror, `storage/filter_mirror.rs::restore` seeds the
//! account before the first tag event. Its `observe` function submits
//! the reconciled record through `storage/eeprom/filter_queue.rs` to the
//! ordered writer in `crates/purifier-storage/src/sync/filter_binding.rs`.
//!
//! Without a reader, `motor/polled.rs` charges the same wear into
//! `NumericUsage` in `numeric_usage.rs`. That account converts radio
//! values and supplies checkpoints to `runtime/segments/settings.rs`.
//! In crates/purifier-storage/src, segmented/filter.rs selects and encodes
//! the record. Records::filter_step in purifier-storage/src/segmented.rs verifies readback.
mod account;
mod numeric_usage;
mod tag;

#[cfg(test)]
mod tests;

use crate::Appliance;
pub(crate) use account::TagAccount;
pub(crate) use numeric_usage::NumericUsage;
use purifier_core::profile::{AirSample, Rpm};

/// Running seconds between checkpoints of the tag and machine statistics.
pub(crate) const CHECKPOINT_SECONDS: u32 = 300;

impl Appliance {
    /// Apply a targeted adjustment, charge actual drive and publish the
    /// resulting account before presenting or reporting the filter.
    pub(crate) fn account_filter(
        &mut self,
        now_ms: u64,
        contacts: u8,
        speed: Option<Rpm>,
        local_air: AirSample,
        requested: Option<Rpm>,
    ) {
        // The reader can report a replacement between a UART command
        // and this control pass. Only the addressed tag may be reset.
        if let Some(hours) = self.io.link.model_state.filter_set.take()
            && contacts == 0
            && let Some(addressed) = self.io.link.model_state.tag
            && self.io.filter.current_uid() == Some(addressed.uid)
        {
            self.io.filter.set_hours(hours);
        }
        self.io.filter.step(
            now_ms,
            speed.is_some(),
            local_air.band().unwrap_or_default(),
            local_air.pm25,
            requested.map_or(0, Rpm::get),
            crate::product(self.io.model()).speeds,
        );
        if self.io.filter.retry_scan() {
            self.io.rescan = true;
        }
        self.io.link.model_state.filter_days = self.io.filter.days_left();
        self.io.link.model_state.tag = self.io.filter.tag();
    }
}
