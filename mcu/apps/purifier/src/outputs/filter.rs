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
/// Seconds of applied drive between two updates of the tag.
pub(super) const WRITE_EVERY_S: u16 = 300;

/// Identity of a filter tag.
type Uid = [u8; 7];

enum Presence {
    Unconfirmed,
    Missing,
    Readable,
}

/// Use of the filter, kept on its tag. The cached counter survives a door
/// opening or lost read so the same tag can be reconciled on the next scan.
pub(crate) struct Filter {
    life: Lifetime,
    uid: Option<Uid>,
    /// Pages 4 to 7 of that tag.
    pages: Option<[u8; 16]>,
    /// Weighted use in half seconds.
    half_s: u64,
    since_write: u16,
    presence: Presence,
    explicit: bool,
    next_second: Option<u64>,
}

impl Filter {
    pub(crate) const fn new(life: Lifetime) -> Self {
        Self {
            life,
            uid: None,
            pages: None,
            half_s: 0,
            since_write: 0,
            presence: Presence::Unconfirmed,
            explicit: false,
            next_second: None,
        }
    }
    /// The host sets the used hours. The tag gets them with the next scan, which is
    /// due now.
    pub(crate) fn set_hours(&mut self, hours: u16) {
        if self.known() {
            self.half_s = u64::from(hours).saturating_mul(7200);
            self.explicit = true;
        }
    }
    pub(crate) const fn known(&self) -> bool {
        matches!(self.presence, Presence::Readable)
    }
    pub(crate) const fn missing(&self) -> bool {
        matches!(self.presence, Presence::Missing)
    }
    /// A door was open: the filter may be another one.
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
    }
    /// A tag was read. True: its use is to be written.
    pub(crate) fn read(&mut self, uid: Uid, use_s: u32) -> bool {
        if use_s == u32::MAX {
            return false;
        }
        self.presence = Presence::Readable;
        let half_s = u64::from(use_s) * 2;
        if self.uid == Some(uid) {
            if !self.explicit {
                self.half_s = self.half_s.max(half_s);
            }
            return self.write_due() && self.use_s() != use_s;
        }
        self.uid = Some(uid);
        self.pages = None;
        self.half_s = half_s;
        self.since_write = 0;
        self.explicit = false;
        false
    }
    /// Pages 4 to 7 of the known tag.
    pub(crate) fn describe(&mut self, pages: [u8; 16]) {
        if self.known() {
            self.pages = Some(pages);
        }
    }
    pub(crate) fn current_uid(&self) -> Option<Uid> {
        if self.known() { self.uid } else { None }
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
        self.since_write = 0;
        self.explicit = false;
    }
    pub(crate) const fn write_due(&self) -> bool {
        self.known() && (self.explicit || self.since_write >= WRITE_EVERY_S)
    }
    pub(crate) fn use_s(&self) -> u32 {
        purifier_core::filter::stored_seconds(self.half_s)
    }
    /// Count only applied drive time. Bad air wears the filter faster.
    pub(crate) fn step(&mut self, now: u64, on: bool, band: u8) {
        if !on {
            self.next_second = None;
            return;
        }
        let next = self.next_second.get_or_insert(now.saturating_add(1000));
        if now < *next {
            return;
        }
        *next = next.saturating_add(1000).max(now);
        if self.known() {
            let wear = purifier_core::Wear::from_band(on, Some(band));
            self.half_s = self
                .half_s
                .saturating_add(u64::from(wear.map_or(0, purifier_core::Wear::half_seconds)));
            self.since_write = self.since_write.saturating_add(1);
        }
    }
    fn hours(&self) -> u32 {
        self.use_s() / 3600
    }
    pub(crate) fn life(&self) -> Option<FilterLife> {
        self.known().then(|| FilterLife {
            life_pct: self.life.percent(self.hours()),
            used_hours: u16::try_from(self.hours()).unwrap_or(u16::MAX),
        })
    }
    pub(crate) fn days_left(&self) -> Option<u16> {
        if !self.known() {
            return None;
        }
        u16::try_from(self.life.hours.saturating_sub(self.hours()) / 24).ok()
    }
}
