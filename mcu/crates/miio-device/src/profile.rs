//! Product-selected identity, report order and property semantics. The parser and
//! service 91 never need to infer a product from the incoming property numbers.
use super::{Spell, View, code};

/// Wire addresses. Properties, actions and events have separate namespaces.
pub type Address = (u16, u16);

/// Boot announcement sequence. A missing version skips only the version line.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Startup {
    /// Model, BLE product ID, MCU version.
    Legacy(u16),
    /// Optional preamble, model, MCU version, optional BLE product ID.
    VersionFirst {
        /// Emit the echo control line before the model.
        echo_off: bool,
        /// Some modules have no BLE announcement.
        ble: Option<u16>,
    },
}

/// Common logical fields. Unimplemented addresses have no binding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(missing_docs)]
pub enum Field {
    Power,
    Fault,
    Mode,
    Preset,
    Favorite,
    Pm25,
    Humidity,
    Temperature,
    FilterLife,
    FilterHours,
    Buzzer,
    ChildLock,
    Brightness,
    MotorRpm,
    TargetRpm,
    Door,
    Product(Extra),
}

/// Additional values kept out of the v17 wire cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extra {
    /// Coarse particle index, no mass unit.
    Index,
    /// PM classification (0..5).
    Band,
    /// Smartmi gas quality index.
    Gas,
    /// Local Smartmi gesture control.
    Gestures,
    /// Display temperature units.
    Units,
    /// Simulated Elite plasma request.
    Plasma,
    /// Simulated Elite UV request.
    Uv,
    /// Simulated 4/4 Pro ionizer request.
    Ionizer,
    /// Days until the filter is worn.
    FilterDays,
    /// Speed of Favorite mode.
    FavoriteRpm,
    /// Favorite level, or one past the last when no level has the speed.
    FavoriteLevel,
    /// Band 1 to 3 of the requested speed. A write selects Manual at that level.
    SpeedBand,
    /// Manual level. A write also selects Manual.
    ManualLevel,
    /// Filter tag UID, last byte first.
    TagUid,
    /// One of the tag's pages 4 to 7, counted from 0.
    TagPage(u8),
    /// Tag page 5 read as a decimal number.
    TagProduct,
    /// Why the controller started: 0 power, 1 software, 3 watchdog.
    ResetCause,
    /// Dialling code of the country, -1 until the host has written one.
    Country,
    /// Band of PM2.5 alone, 0 to 5.
    PmBand,
    /// Seconds left of what the host wrote.
    AirHold,
    /// Room areas in square metres for each favorite level.
    Areas,
    /// Cleaned air, m³.
    Volume,
    /// Seconds switched on.
    RunningSeconds,
    /// Mean PM2.5 of the samples taken every five minutes.
    MeanPm25,
    /// Used filter hours, read and set.
    UsedHours,
    /// The same, only set.
    SetUsedHours,
    /// Hours a filter lasts.
    FilterHoursMax(u16),
    /// Filter tag UID in its own order, two capital digits per byte.
    TagUidText,
    /// Page 4 + n of the tag, last byte first.
    TagPageBack(u8),
    /// A list that is the same on every unit.
    Text(&'static str),
}

/// What the filter's tag says about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag {
    /// Seven-byte UID.
    pub uid: [u8; 7],
    /// Pages 4 to 7, once they were read.
    pub pages: Option<[u8; 16]>,
}

impl Tag {
    fn page(self, index: u8) -> Option<[u8; 4]> {
        let (pages, _) = self.pages.as_ref()?.as_chunks();
        pages.get(usize::from(index)).copied()
    }
}

/// Only the application owns device I/O. These are readings and requests.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct ProductData {
    /// Top contact, independent of the lower filter door on 4 and 4 Pro.
    pub grille_open: bool,
    /// Latest fresh unitless coarse index.
    pub coarse: Option<u16>,
    /// Current classification, independent of the motor's transition delay.
    pub band: Option<u8>,
    /// Smartmi gas index, when available.
    pub gas: Option<u16>,
    /// Local gesture control.
    pub gestures: bool,
    /// Display Fahrenheit when set.
    pub fahrenheit: bool,
    /// Plasma of the Elite may run.
    pub plasma: Plasma,
    /// UV of the Elite may run.
    pub uv: bool,
    /// The ionizer of 4 and 4 Pro may run.
    pub ionizer: bool,
    /// Days left at the lowest wear.
    pub filter_days: Option<u16>,
    /// Identity of the filter's tag.
    pub tag: Option<Tag>,
    /// Favorite speed, and whether a level has it.
    pub favorite_rpm: Option<(u16, bool)>,
    /// Band 1 to 3 of the last requested speed.
    pub speed_band: Option<u8>,
    /// Why the controller started.
    pub reset_cause: u8,
    /// Country the host has written.
    pub country: Option<i32>,
    /// Band of PM2.5 without the coarse index.
    pub pm_band: Option<u8>,
    /// Seconds left of what the host wrote.
    pub air_hold: i32,
    /// No readable filter tag on a board that needs one.
    pub filter_missing: bool,
    /// An open contact refuses to switch on.
    pub power_refused: bool,
    /// Used filter hours the host asks for.
    pub filter_set: Option<u16>,
    /// Cleaned air in m³ and the mean PM2.5 of the samples.
    pub cleaned: Option<(u32, u32)>,
    /// Seconds switched on.
    pub running_s: Option<u32>,
}

/// Setting of the Elite's plasma stage. Sleep is without it unless it was switched on
/// there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plasma {
    /// Switched on.
    pub on: bool,
    /// In Sleep too.
    pub in_sleep: bool,
}

impl Plasma {
    /// Whether it may run now.
    #[must_use]
    pub const fn runs(self, asleep: bool) -> bool {
        self.on && (self.in_sleep || !asleep)
    }

    /// The host or the key switches it. Off always ends it in Sleep, and off in Sleep
    /// leaves the other modes alone.
    pub const fn switch(&mut self, on: bool, asleep: bool) {
        if on {
            self.on = true;
            self.in_sleep |= asleep;
        } else {
            self.on &= asleep;
            self.in_sleep = false;
        }
    }
}

/// Mode code of Sleep.
const SLEEP: u8 = 1;

/// 4 Pro: areas of the filters, and of the one with product number 50.
const AREAS: &str = "10~17,13~22,18~31,20~34,23~39,26~44,28~47,29~50,31~53,32~55,33~57,35~60";
const AREAS_50: &str = "7~13,9~16,14~25,15~26,17~30,20~34,21~36,22~38,24~41,25~43,26~45,28~48";

/// Favorite level of a speed that is not in the list of twelve.
const NO_LEVEL: u16 = 12;

/// Four decimal places. A byte that is no ASCII digit counts as 0.
fn decimal(page: [u8; 4]) -> u16 {
    page.iter()
        .map(|byte| match byte {
            b'0'..=b'9' => u16::from(byte & 0x0f),
            _ => 0,
        })
        .fold(0, |sum, digit| sum.saturating_mul(10).saturating_add(digit))
}

impl ProductData {
    /// Apply a typed write from the selected profile.
    pub fn write(&mut self, field: Extra, value: super::Scalar) -> i32 {
        use super::Scalar;
        match (field, value) {
            (Extra::Index | Extra::Band | Extra::Gas | Extra::FilterDays, _) => {
                return code::NOT_WRITABLE;
            }
            // The original has no handler for these.
            (
                Extra::TagUid
                | Extra::TagPage(_)
                | Extra::TagProduct
                | Extra::ResetCause
                | Extra::PmBand
                | Extra::Volume
                | Extra::MeanPm25
                | Extra::RunningSeconds
                | Extra::TagUidText
                | Extra::TagPageBack(_)
                | Extra::FilterHoursMax(_)
                | Extra::Text(_)
                | Extra::Areas,
                _,
            ) => return code::UNKNOWN,
            (Extra::UsedHours | Extra::SetUsedHours, Scalar::Int(n @ 0..=10_000)) => {
                // Without a tag there is nothing to keep it on.
                if self.tag.is_none() {
                    return code::FAILED;
                }
                self.filter_set = u16::try_from(n).ok();
            }
            (Extra::Country, Scalar::Int(n)) => self.country = Some(n),
            (Extra::AirHold, Scalar::Int(n @ 0..)) => self.air_hold = n,
            (Extra::Gestures, Scalar::Bool(b)) => self.gestures = b,
            (Extra::Units, Scalar::Int(n @ 1..=2)) => self.fahrenheit = n == 2,
            (Extra::Uv, Scalar::Bool(b)) => self.uv = b,
            (Extra::Ionizer, Scalar::Bool(b)) => self.ionizer = b,
            _ => return code::BAD_VALUE,
        }
        code::OK
    }

    fn value(self, field: Extra, v: &View) -> Option<Spell> {
        match field {
            Extra::Index => self
                .coarse
                .filter(|n| (1..=100).contains(n))
                .map(Spell::Num),
            Extra::Band => self.band.filter(|&b| b <= 5).map(|b| Spell::Num(b.into())),
            Extra::Gas => self.gas.filter(|&v| v <= 500).map(Spell::Num),
            Extra::Gestures => Some(Spell::Bool(self.gestures)),
            Extra::Units => Some(Spell::Num(if self.fahrenheit { 2 } else { 1 })),
            Extra::Plasma => Some(Spell::Bool(self.plasma.runs(v.mode == SLEEP))),
            Extra::Uv => Some(Spell::Bool(self.uv)),
            Extra::Ionizer => Some(Spell::Bool(self.ionizer)),
            Extra::FilterDays => self.filter_days.map(Spell::Num),
            Extra::FavoriteRpm => self.favorite_rpm.map(|(rpm, _)| Spell::Num(rpm)),
            Extra::FavoriteLevel => Some(Spell::Num(match self.favorite_rpm {
                Some((_, false)) => NO_LEVEL,
                _ => v.favorite.into(),
            })),
            Extra::SpeedBand => Some(Spell::Num(self.speed_band.unwrap_or(1).into())),
            Extra::ManualLevel => Some(Spell::Num(v.preset.into())),
            Extra::TagUid => self.tag.map(|tag| Spell::Uid(tag.uid)),
            Extra::TagPage(index) => self.tag?.page(index).map(Spell::Page),
            Extra::TagProduct => self.tag?.page(1).map(|page| Spell::Quoted(decimal(page))),
            Extra::ResetCause => Some(Spell::Num(self.reset_cause.into())),
            Extra::Country => Some(Spell::Int(self.country.unwrap_or(-1))),
            Extra::PmBand => self.pm_band.map(|band| Spell::Num(band.into())),
            Extra::AirHold => Some(Spell::Int(self.air_hold)),
            Extra::Volume => self.cleaned.map(|c| Spell::Int(c.0.cast_signed())),
            Extra::RunningSeconds => self.running_s.map(|s| Spell::Int(s.cast_signed())),
            Extra::MeanPm25 => self.cleaned.map(|c| Spell::Int(c.1.cast_signed())),
            Extra::UsedHours => v.filter_hours.map(Spell::Num),
            Extra::SetUsedHours => None,
            Extra::FilterHoursMax(hours) => Some(Spell::Num(hours)),
            Extra::TagUidText => self.tag.map(|tag| Spell::UidText(tag.uid)),
            Extra::TagPageBack(index) => self.tag?.page(index).map(|[a, b, c, d]| {
                // Last byte first.
                Spell::Page([d, c, b, a])
            }),
            Extra::Text(text) => Some(Spell::Word(text)),
            Extra::Areas => Some(Spell::Word(
                match self.tag.and_then(|tag| tag.page(1)).map(decimal) {
                    Some(50) => AREAS_50,
                    _ => AREAS,
                },
            )),
        }
    }

    /// What a read gives without a tag. Reports leave these out.
    const fn blank(field: Extra) -> Option<Spell> {
        match field {
            Extra::TagUid => Some(Spell::Uid([0; 7])),
            Extra::TagUidText => Some(Spell::UidText([0; 7])),
            Extra::TagPage(_) | Extra::TagPageBack(_) => Some(Spell::Page([0; 4])),
            Extra::TagProduct => Some(Spell::Quoted(0)),
            _ => None,
        }
    }
}

/// Product-specific properties in report order. A field may have multiple addresses.
pub type Bindings = &'static [(Address, Field)];

/// The stock 3H has extra EEPROM-backed values and its own read/write conventions.
#[derive(Clone, Copy)]
pub enum Properties {
    /// Legacy 3H compatibility.
    V17,
    /// Product bindings, followed by any product-specific additions.
    Mapped(Bindings, Bindings),
}

/// A static MIIO description supplied by the application.
pub struct Profile {
    /// Argument of the model announcement.
    pub model: &'static str,
    /// Identity lines.
    pub startup: Startup,
    /// Report order and get/set bindings.
    pub properties: Properties,
    /// Addresses available to GET or SET but excluded from notifications.
    pub quiet: Bindings,
    /// Maximum valid tachometer reading on the stock wire.
    pub rpm_limit: u16,
    /// Wire brightness decreases as light output increases.
    pub inverted_brightness: bool,
    /// Maximum reported PM2.5.
    pub pm_limit: u16,
    /// Maximum used filter hours.
    pub hours_limit: u16,
    /// Door open event where supported.
    pub door: Option<Address>,
    /// Top-grille opening event on boards with a confirmed separate input.
    pub grille: Option<Address>,
    /// Filter exhausted event.
    pub spent: Address,
    /// Child lock notification.
    pub locked: Address,
    /// Stalled motor event.
    pub stalled: Option<Address>,
    /// Toggle power, mode, fan level and filter reset actions.
    pub actions: [Option<Address>; 4],
    /// `down update_fw auto` and `down update_fw force` count as `down update_fw`.
    pub update_words: bool,
}
impl Profile {
    /// Resolve aliases for both reads and writes.
    #[must_use]
    pub fn field(&self, id: Address) -> Option<Field> {
        match self.properties {
            Properties::V17 => None,
            Properties::Mapped(base, extra) => base
                .iter()
                .chain(extra)
                .chain(self.quiet)
                .find(|(key, _)| *key == id)
                .map(|(_, f)| *f),
        }
    }

    /// The same mapping converts brightness in either direction.
    #[must_use]
    pub const fn brightness(&self, level: u8) -> u8 {
        if self.inverted_brightness {
            2u8.saturating_sub(level)
        } else {
            level
        }
    }
    pub(super) fn read(&self, id: Address, v: &View) -> Result<Spell, i32> {
        let field = self.field(id).ok_or(code::NOT_FOUND)?;
        let value = self.value(field, v);
        let value = value.or_else(|| match field {
            Field::Product(extra) => ProductData::blank(extra),
            _ => None,
        });
        value.ok_or(code::FAILED)
    }

    pub(super) fn value(&self, field: Field, v: &View) -> Option<Spell> {
        use Field::{
            Brightness, Buzzer, ChildLock, Door, Fault, Favorite, FilterHours, FilterLife,
            Humidity, Mode, MotorRpm, Pm25, Power, Preset, TargetRpm, Temperature,
        };
        match field {
            Power => Some(Spell::Bool(v.power)),
            Fault => Some(Spell::Num(v.fault.into())),
            Mode => Some(Spell::Num(v.mode.into())),
            Preset => Some(Spell::Num(v.preset.into())),
            Favorite => Some(Spell::Num(v.favorite.into())),
            Pm25 => v.pm25.map(|pm| Spell::Num(pm.min(self.pm_limit))),
            Humidity => v
                .humidity
                .filter(|&h| h <= 100)
                .map(|h| Spell::Num(h.into())),
            Temperature => v
                .temp_deci
                .filter(|t| (-300..=1000).contains(t))
                .map(Spell::Deci),
            FilterLife => v
                .filter_life
                .filter(|&n| n <= 100)
                .map(|n| Spell::Num(n.into())),
            FilterHours => v
                .filter_hours
                .filter(|&h| h <= self.hours_limit)
                .map(Spell::Num),
            Buzzer => Some(Spell::Bool(v.buzzer)),
            ChildLock => Some(Spell::Bool(v.child_lock)),
            Brightness => Some(Spell::Num(v.brightness.into())),
            MotorRpm => v
                .motor_rpm
                .filter(|&rpm| rpm <= self.rpm_limit)
                .map(Spell::Num),
            TargetRpm => v.motor_set_rpm.filter(|&rpm| rpm <= 2000).map(Spell::Num),
            Door => Some(Spell::Bool(v.door_open)),
            Field::Product(extra) => v.product.value(extra, v),
        }
    }
}

/// Compatibility profile used by the original constructors.
pub static MB3: Profile = Profile {
    model: "zhimi.airpurifier.mb3",
    startup: Startup::Legacy(super::BLE_PRODUCT),
    properties: Properties::V17,
    quiet: &[],
    rpm_limit: 3000,
    inverted_brightness: true,
    pm_limit: 600,
    hours_limit: 10000,
    door: Some((9, 2)),
    grille: None,
    spent: (9, 1),
    locked: (8, 1),
    stalled: None,
    actions: [Some((8, 1)), Some((8, 2)), None, None],
    update_words: false,
};
