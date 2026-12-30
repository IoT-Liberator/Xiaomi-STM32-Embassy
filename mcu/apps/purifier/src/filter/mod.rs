//! Filter wear and reporting. Both drive paths use WearClock::charge in
//! crates/purifier-core/src/filter.rs. Only applied drive contributes to wear.
//!
//! With a reader, account.rs reconciles the UID and counter. The control
//! pass below publishes the result. See tag.rs for reader events and
//! storage/filter_mirror.rs for optional EEPROM persistence.
//! The storage/eeprom/filter_queue.rs worker passes the pair to the ordered
//! writer in crates/purifier-storage/src/sync/filter_binding.rs.
//!
//! Without a reader, polling/motor.rs charges the same wear into NumericUsage.
//! projection.rs converts the counter to radio units and requests checkpoints
//! from the record manager in crates/purifier-storage/src/segmented.rs.
mod account;
mod projection;
mod tag;

#[cfg(test)]
mod tests;

use crate::Appliance;
pub(crate) use account::{Lifetime, TagAccount};
pub(crate) use projection::NumericUsage;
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
        );
        if self.io.filter.retry_scan() {
            self.io.rescan = true;
        }
        self.io.link.model_state.filter_days = self.io.filter.days_left();
        self.io.link.model_state.tag = self.io.filter.tag();
    }
}
