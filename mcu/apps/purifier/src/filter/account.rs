//! Reconcile tag wear with an optional EEPROM mirror. A valid use page
//! binds writes to that UID until a door opening, tag loss or replacement.
//! products/purifier/<product>/mod.rs supplies the filter rating and rounding.
//! See ../storage/filter_mirror.rs for the boot seed and the write back
//! to EEPROM after reconciling the reader, contact and explicit commands.
use super::CHECKPOINT_SECONDS;
use crate::Appliance;
use miio_device::profile::Tag;
pub(crate) use purifier_core::filter::Lifetime;
use purifier_core::{FilterLife, filter::WearClock};
use purifier_sensors::{
    filter::{Accounting, Statistics, accept_replacement_or_newer},
    rfid::TagRead,
};

type Uid = [u8; 7];

#[derive(Default)]
enum Presence {
    #[default]
    Unconfirmed,
    Missing,
    Readable,
}

/// A filter with an optional EEPROM record. Only a fresh read authorizes
/// tag writes. A door edge revokes authorization without erasing wear.
pub(crate) struct TagAccount {
    account: Accounting<CHECKPOINT_SECONDS>,
    mirror: Option<Mirror>,
    pages: Option<[u8; 16]>,
    presence: Presence,
    explicit: bool,
    checkpoint: bool,
    statistics: Option<Statistics>,
    clock: WearClock,
}

#[derive(Default)]
struct Mirror {
    uid: Option<Uid>,
    valid: bool,
    interrupted: bool,
    dirty: bool,
}

impl TagAccount {
    pub(crate) const fn new(lifetime: Lifetime) -> Self {
        Self {
            account: Accounting::new(0, lifetime),
            mirror: None,
            pages: None,
            presence: Presence::Unconfirmed,
            explicit: false,
            checkpoint: false,
            statistics: None,
            clock: WearClock::new(),
        }
    }

    pub(super) fn set_hours(&mut self, hours: u16) {
        self.set_use(u32::from(hours) * 3600);
    }

    fn set_use(&mut self, seconds: u32) {
        if self.known() {
            self.account.set_use(seconds);
            self.explicit = true;
            if let Some(record) = &mut self.mirror {
                record.dirty = true;
            }
        }
    }

    fn available(&self) -> bool {
        self.known() || self.mirror.as_ref().is_some_and(|record| record.valid)
    }

    pub(super) const fn known(&self) -> bool {
        matches!(self.presence, Presence::Readable)
    }

    pub(crate) const fn missing(&self) -> bool {
        matches!(self.presence, Presence::Missing)
    }

    pub(super) fn forget(&mut self) {
        self.invalidate(Presence::Unconfirmed);
    }

    pub(super) fn lost(&mut self) {
        self.invalidate(Presence::Missing);
    }

    fn invalidate(&mut self, presence: Presence) {
        self.presence = presence;
        self.pages = None;
        self.explicit = false;
        self.checkpoint = false;
    }

    /// The same UID always keeps the larger count unless a command
    /// addressed this readable tag during the current closed interval.
    pub(super) fn read(&mut self, uid: Uid, use_s: u32) -> bool {
        if use_s == u32::MAX {
            return false;
        }
        if self.current_uid() != Some(uid) {
            self.forget();
        }
        if !self.explicit {
            let previous = self.mirror.as_ref().and_then(|record| record.uid);
            let valid = self.mirror.as_ref().is_none_or(|record| record.valid);
            let tag = TagRead {
                uid,
                use_s: Some(use_s),
                pages: None,
            };
            if self
                .account
                .reconcile(tag, previous, |other, tag, stored| {
                    !valid || accept_replacement_or_newer(other, tag, stored)
                })
                .is_some()
                && let Some(record) = &mut self.mirror
            {
                record.uid = Some(uid);
                record.valid = true;
                record.interrupted = false;
                record.dirty = true;
            }
        }
        self.presence = Presence::Readable;
        self.write_due() && self.use_s() != use_s
    }
    /// Pages 4 to 7 of the known tag.
    pub(super) fn describe(&mut self, pages: [u8; 16]) {
        if self.known() {
            self.pages = Some(pages);
        }
    }
    pub(super) fn current_uid(&self) -> Option<Uid> {
        self.known()
            .then(|| self.account.write_back().map(|(id, _)| id))
            .flatten()
    }
    pub(super) fn tag(&self) -> Option<Tag> {
        Some(Tag {
            uid: self.current_uid()?,
            pages: self.pages,
        })
    }
    /// The pending write was requested explicitly and may lower this tag's use.
    pub(super) const fn explicit_write(&self) -> bool {
        self.explicit
    }
    /// Retire the write intent even if confirmation was lost.
    pub(super) fn written(&mut self) {
        self.checkpoint = false;
        self.explicit = false;
    }
    pub(super) fn retry_scan(&mut self) -> bool {
        !self.known() && core::mem::take(&mut self.checkpoint)
    }
    pub(super) const fn write_due(&self) -> bool {
        self.known() && (self.explicit || self.checkpoint)
    }
    pub(super) fn use_s(&self) -> u32 {
        self.account.stored_use()
    }
    /// Count only applied drive time. Bad air wears the filter faster.
    pub(super) fn step(
        &mut self,
        now: u64,
        on: bool,
        band: u8,
        pm25: Option<u16>,
        requested_rpm: u16,
        profile: &purifier_core::profile::SpeedProfile,
    ) {
        let Some(wear) = self.clock.charge(now, on, || Some(band)) else {
            return;
        };
        // Machine time and the next scan still advance without a readable
        // UID. Only a known account can accrue wear on this interval.
        let charge = if self.available() {
            wear.half_seconds()
        } else {
            0
        };
        if let Some(stats) = self
            .account
            .tick(Some(charge), pm25, requested_rpm, |seconds, rpm| {
                profile.volume_at(seconds, rpm)
            })
        {
            self.checkpoint = true;
            self.statistics = Some(stats);
            if let Some(record) = &mut self.mirror {
                record.dirty |= record.valid;
            }
        }
    }
    pub(crate) fn life(&self) -> Option<FilterLife> {
        self.available().then(|| self.account.life())
    }
    pub(super) fn days_left(&self) -> Option<u16> {
        self.available().then(|| self.account.days_left())
    }
}

impl Appliance {
    /// Seed the optional EEPROM mirror once, before accepting reader events.
    pub fn restore_filter_mirror(&mut self, uid: Option<Uid>, seconds: u32, interrupted: bool) {
        let filter = &mut self.io.filter;
        let valid = !interrupted && seconds != u32::MAX;
        filter.account.set_use(if valid { seconds } else { 0 });
        filter.mirror = Some(Mirror {
            uid,
            valid,
            interrupted,
            ..Mirror::default()
        });
    }

    #[cfg(any(feature = "board", test))]
    pub(crate) fn factory_filter_use(&self) -> Option<(u32, Lifetime)> {
        let filter = &self.io.filter;
        (filter.known()
            && !filter
                .mirror
                .as_ref()
                .is_some_and(|record| record.interrupted))
        .then(|| (filter.use_s(), filter.account.lifetime()))
    }

    /// Apply a local filter reset, even on an erased but recognised EEPROM.
    /// No later tag may inherit permission to lower its counter.
    pub fn reset_filter(&mut self) {
        if self.standalone_filter_reset() {
            return;
        }
        let filter = &mut self.io.filter;
        if let Some(record) = &mut filter.mirror {
            if record.interrupted {
                return;
            }
            record.valid = true;
            record.dirty = true;
        } else if !filter.known() {
            return;
        }
        filter.account.reset();
        filter.explicit = filter.known();
    }

    /// Apply a weighted-second command already accepted for the current UID.
    pub fn set_filter_use(&mut self, seconds: u32) {
        self.io.filter.set_use(seconds);
    }

    /// Apply the v17 lifetime from storage or a host write without changing wear.
    pub fn set_filter_max(&mut self, hours: u32) {
        self.io.filter.account.set_max_hours(hours);
    }

    /// Drain one reconciled mirror request. A UID and its value travel together.
    pub fn take_filter_record(&mut self) -> Option<(Option<Uid>, u32)> {
        let filter = &mut self.io.filter;
        let record = filter.mirror.as_mut()?;
        core::mem::take(&mut record.dirty).then(|| (record.uid, filter.account.stored_use()))
    }

    /// Machine statistics at the same running-second boundary as the tag.
    pub fn take_filter_statistics(&mut self) -> Option<Statistics> {
        self.io.filter.statistics.take()
    }
}
