//! Filter wear and tag accounting. See `model.rs` for lifetime and rounding.
use miio_device::profile::Tag;

use purifier_core::FilterLife;
/// Hours a filter lasts at the lowest wear, and how the rest is rounded.
#[derive(Clone, Copy)]
pub(crate) struct Lifetime {
    pub(crate) hours: u32,
    /// The rest is rounded down, as on Smartmi. Elsewhere the worn part is.
    pub(crate) floor: bool,
}

impl Lifetime {
    pub(super) fn percent(self, used: u32) -> u8 {
        let left = if self.floor {
            self.hours.saturating_sub(used).saturating_mul(100) / self.hours
        } else {
            100u32.saturating_sub(used.saturating_mul(100) / self.hours)
        };
        u8::try_from(left).unwrap_or(0)
    }
}

use purifier_sensors::{
    filter::{Accounting, Statistics, accept_replacement_or_newer},
    rfid::TagRead,
};

/// Seconds of applied drive per save.
pub(crate) const WRITE_EVERY_S: u32 = 300;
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
pub(crate) struct Filter {
    life: Lifetime,
    account: Accounting<WRITE_EVERY_S>,
    mirror: Option<Mirror>,
    pages: Option<[u8; 16]>,
    presence: Presence,
    explicit: bool,
    checkpoint: bool,
    clock: purifier_core::filter::WearClock,
}

#[derive(Default)]
struct Mirror {
    uid: Option<Uid>,
    valid: bool,
    interrupted: bool,
    dirty: bool,
    statistics: Option<Statistics>,
}

impl Filter {
    pub(crate) const fn new(life: Lifetime) -> Self {
        Self {
            life,
            account: Accounting::from_stored(0, life.hours),
            mirror: None,
            pages: None,
            presence: Presence::Unconfirmed,
            explicit: false,
            checkpoint: false,
            clock: purifier_core::filter::WearClock::new(),
        }
    }

    pub(crate) fn set_hours(&mut self, hours: u16) {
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

    pub(crate) const fn known(&self) -> bool {
        matches!(self.presence, Presence::Readable)
    }

    pub(crate) const fn missing(&self) -> bool {
        matches!(self.presence, Presence::Missing)
    }

    pub(crate) fn forget(&mut self) {
        self.invalidate(Presence::Unconfirmed);
    }

    pub(crate) fn lost(&mut self) {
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
    pub(crate) fn read(&mut self, uid: Uid, use_s: u32) -> bool {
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
    pub(crate) fn describe(&mut self, pages: [u8; 16]) {
        if self.known() {
            self.pages = Some(pages);
        }
    }
    pub(crate) fn current_uid(&self) -> Option<Uid> {
        self.known()
            .then(|| self.account.write_back().map(|(id, _)| id))
            .flatten()
    }
    pub(crate) fn tag(&self) -> Option<Tag> {
        Some(Tag {
            uid: self.current_uid()?,
            pages: self.pages,
        })
    }
    /// The pending write was requested explicitly and may lower this tag's use.
    pub(crate) const fn explicit_write(&self) -> bool {
        self.explicit
    }
    /// The value on the tag was confirmed, or writing it failed: the next try
    /// is due after the usual time.
    pub(crate) fn written(&mut self) {
        self.checkpoint = false;
        self.explicit = false;
    }
    pub(crate) fn retry_scan(&mut self) -> bool {
        !self.known() && core::mem::take(&mut self.checkpoint)
    }
    pub(crate) const fn write_due(&self) -> bool {
        self.known() && (self.explicit || self.checkpoint)
    }
    pub(crate) fn use_s(&self) -> u32 {
        self.account.stored_use()
    }
    /// Count only applied drive time. Bad air wears the filter faster.
    pub(crate) fn step(
        &mut self,
        now: u64,
        on: bool,
        band: u8,
        pm25: Option<u16>,
        requested_rpm: u16,
    ) {
        let Some(wear) = self.clock.charge(now, on, || Some(band)) else {
            return;
        };
        if self
            .mirror
            .as_ref()
            .map_or(!self.known(), |record| record.interrupted)
        {
            return;
        }
        if let Some(stats) = self.account.tick(
            Some(wear.half_seconds()),
            pm25,
            u32::from(requested_rpm),
            volume,
        ) {
            self.checkpoint = true;
            if let Some(record) = &mut self.mirror {
                record.statistics = Some(stats);
                record.dirty |= record.valid;
            }
        }
    }
    fn hours(&self) -> u32 {
        self.use_s() / 3600
    }
    pub(crate) fn life(&self) -> Option<FilterLife> {
        if self.mirror.is_some() {
            return self.available().then(|| self.account.life());
        }
        self.available().then(|| FilterLife {
            life_pct: self.life.percent(self.hours()),
            used_hours: u16::try_from(self.hours()).unwrap_or(u16::MAX),
        })
    }
    pub(crate) fn days_left(&self) -> Option<u16> {
        if !self.available() {
            return None;
        }
        u16::try_from(self.life.hours.saturating_sub(self.hours()) / 24).ok()
    }
}

impl crate::Appliance {
    /// Seed the optional EEPROM mirror once, before accepting reader events.
    pub fn restore_filter_mirror(
        &mut self,
        uid: Option<Uid>,
        seconds: u32,
        max_hours: u32,
        interrupted: bool,
    ) {
        let filter = &mut self.io.filter;
        let valid = !interrupted && seconds != u32::MAX;
        filter.account = Accounting::from_stored(if valid { seconds } else { 0 }, max_hours);
        filter.mirror = Some(Mirror {
            uid,
            valid,
            interrupted,
            ..Mirror::default()
        });
    }

    /// Apply a local filter reset, even on an erased but recognised EEPROM.
    /// No later tag may inherit permission to lower its counter.
    pub fn reset_filter(&mut self) {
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

    /// Update the configurable lifetime without changing wear.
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
        self.io.filter.mirror.as_mut()?.statistics.take()
    }
}

/// Preserve each calibrated level's exact delivery despite clock quantization.
/// Continuous Auto can also land between levels, where the profile interpolates.
fn volume(seconds: u32, requested_rpm: u32) -> u32 {
    let hz = requested_rpm / u32::from(purifier_core::profile::Rpm::RPM_PER_HZ);
    use link_service::eeprom_values::{EepromValues, FAVORITE_RPM};
    // The speed list is in rpm, four per hertz, rounded down to the clock (390 rpm -> 97 Hz).
    let rpm = FAVORITE_RPM
        .iter()
        .copied()
        .find(|rpm| rpm / u32::from(purifier_core::profile::Rpm::RPM_PER_HZ) == hz)
        .unwrap_or_else(|| hz.saturating_mul(u32::from(purifier_core::profile::Rpm::RPM_PER_HZ)));
    EepromValues::volume_for(seconds, rpm)
}

impl crate::Appliance {
    /// Apply a targeted adjustment, charge actual drive and publish the
    /// resulting account before presenting or reporting the filter.
    pub(crate) fn account_filter(
        &mut self,
        now_ms: u64,
        contacts: u8,
        speed: Option<purifier_core::profile::Rpm>,
        local_air: purifier_core::profile::AirSample,
        requested: Option<purifier_core::profile::Rpm>,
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
            requested.map_or(0, purifier_core::profile::Rpm::get),
        );
        if self.io.filter.retry_scan() {
            self.io.rescan = true;
        }
        self.io.link.model_state.filter_days = self.io.filter.days_left();
        self.io.link.model_state.tag = self.io.filter.tag();
    }
}
