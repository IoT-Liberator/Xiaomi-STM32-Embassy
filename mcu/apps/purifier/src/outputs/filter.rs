use miio_device::profile::Tag;
use product_inputs::Model;
use purifier_core::FilterLife;
/// Hours a filter lasts at the lowest wear, and how the rest is rounded.
#[derive(Clone, Copy)]
pub(crate) struct Lifetime {
    pub(crate) hours: u32,
    /// The rest is rounded down, as on Smartmi. Elsewhere the worn part is.
    pub(crate) floor: bool,
}

impl Lifetime {
    pub(crate) const fn of(model: Model) -> Self {
        Self {
            hours: match model {
                Model::Meb1 => 8200,
                Model::Mb5 | Model::Vb4 => 7000,
                Model::Mb3 | Model::Za1 => 3500,
            },
            floor: matches!(model, Model::Za1),
        }
    }
    pub(super) fn percent(self, used: u32) -> u8 {
        let left = if self.floor {
            self.hours.saturating_sub(used).saturating_mul(100) / self.hours
        } else {
            100u32.saturating_sub(used.saturating_mul(100) / self.hours)
        };
        u8::try_from(left).unwrap_or(0)
    }
}
/// Time switched on between two updates of the tag.
pub(super) const WRITE_EVERY_S: u16 = 300;

/// Identity and use of a tag as they were read.
type Uid = [u8; 7];

/// Use of the filter, kept on its tag. After a start or an open door the tag
/// counts, whatever it says. From then on this count does, and goes to the tag.
pub(crate) struct Filter {
    life: Lifetime,
    uid: Option<Uid>,
    /// Pages 4 to 7 of that tag.
    pages: Option<[u8; 16]>,
    /// Weighted use in half seconds.
    half_s: u64,
    since_write: u16,
    /// The scan at the start or after a door gave no readable tag.
    missing: bool,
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
            missing: false,
            next_second: None,
        }
    }
    /// The host sets the used hours. The tag gets them with the next scan, which is
    /// due now.
    pub(crate) fn set_hours(&mut self, hours: u16) {
        if self.uid.is_some() {
            self.half_s = u64::from(hours).saturating_mul(7200);
            self.since_write = WRITE_EVERY_S;
        }
    }
    pub(crate) const fn known(&self) -> bool {
        self.uid.is_some()
    }
    pub(crate) const fn missing(&self) -> bool {
        self.missing
    }
    /// A door was open: the filter may be another one.
    pub(crate) fn forget(&mut self) {
        self.uid = None;
        self.pages = None;
        self.missing = false;
    }
    pub(crate) fn lost(&mut self) {
        self.uid = None;
        self.pages = None;
        self.missing = true;
    }
    /// A tag was read. True: its use is to be written.
    pub(crate) fn read(&mut self, uid: Uid, use_s: u32) -> bool {
        self.missing = false;
        if self.uid == Some(uid) {
            return self.write_due() && self.use_s() != use_s;
        }
        self.uid = Some(uid);
        self.pages = None;
        self.half_s = u64::from(use_s).saturating_mul(2);
        self.since_write = 0;
        false
    }
    /// Pages 4 to 7 of the known tag.
    pub(crate) fn describe(&mut self, pages: [u8; 16]) {
        self.pages = Some(pages);
    }
    pub(crate) fn tag(&self) -> Option<Tag> {
        self.uid.map(|uid| Tag {
            uid,
            pages: self.pages,
        })
    }
    /// The value on the tag was confirmed, or writing it failed: the next try
    /// is due after the usual time.
    pub(crate) fn written(&mut self) {
        self.since_write = 0;
    }
    pub(crate) const fn write_due(&self) -> bool {
        self.uid.is_some() && self.since_write >= WRITE_EVERY_S
    }
    pub(crate) fn use_s(&self) -> u32 {
        u32::try_from(self.half_s / 2).unwrap_or(u32::MAX)
    }
    /// The unit is on. Bad air wears the filter faster.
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
        if self.uid.is_some() {
            self.half_s = self.half_s.saturating_add(match band {
                0..=2 => 2,
                3..=4 => 3,
                _ => 4,
            });
            self.since_write = self.since_write.saturating_add(1);
        }
    }
    fn hours(&self) -> u32 {
        self.use_s() / 3600
    }
    pub(crate) fn life(&self) -> Option<FilterLife> {
        self.uid?;
        Some(FilterLife {
            life_pct: self.life.percent(self.hours()),
            used_hours: u16::try_from(self.hours()).unwrap_or(u16::MAX),
        })
    }
    pub(crate) fn days_left(&self) -> Option<u16> {
        self.uid?;
        u16::try_from(self.life.hours.saturating_sub(self.hours()) / 24).ok()
    }
}
