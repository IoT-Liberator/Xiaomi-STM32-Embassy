//! Values and settings that only some models have, and how each is written by the host and read by
//! it. The application of the Elite, 4, 4 Pro and Smartmi fills it.

use super::{ModelProperty, ranges};
use crate::wire_value::WireValue;
use crate::{DeviceState, code};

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
pub struct ModelState {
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
    /// An erased display-unit word reads back as -1 until explicitly set.
    pub unit_unset: bool,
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
    /// The current scan confirms a writable counter in this closed-door interval.
    pub tag_writable: bool,
    /// Favorite speed, and whether a level has it.
    pub favorite_rpm: Option<(u16, bool)>,
    /// The EEPROM contains no Favorite yet. The safe control fallback remains private.
    pub favorite_unset: bool,
    /// Band 1 to 3 of the last requested speed.
    pub speed_band: Option<u8>,
    /// Why the controller started.
    pub reset_cause: u8,
    /// Country the host has written.
    pub country: Option<i32>,
    /// Country reported by the radio, zero until received.
    pub radio_country: u16,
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
pub(super) const NO_LEVEL: u16 = 12;

/// Four decimal places. A byte that is no ASCII digit counts as 0.
fn decimal(page: [u8; 4]) -> u16 {
    page.iter()
        .map(|byte| match byte {
            b'0'..=b'9' => u16::from(byte & 0x0f),
            _ => 0,
        })
        .fold(0, |sum, digit| sum.saturating_mul(10).saturating_add(digit))
}

impl ModelState {
    /// A retained identity alone does not grant write or reset access.
    #[must_use]
    pub const fn can_adjust_wear(&self) -> bool {
        self.tag.is_some() && self.tag_writable
    }

    /// Apply a typed write from the selected profile.
    pub fn write(&mut self, field: ModelProperty, value: crate::WrittenValue) -> i32 {
        use crate::WrittenValue;
        match (field, value) {
            (
                ModelProperty::Index
                | ModelProperty::Band
                | ModelProperty::Gas
                | ModelProperty::FilterDays,
                _,
            ) => {
                return code::NOT_WRITABLE;
            }
            // The original has no handler for these.
            (
                ModelProperty::TagUid
                | ModelProperty::TagPage(_)
                | ModelProperty::TagProduct
                | ModelProperty::ResetCause
                | ModelProperty::PmBand
                | ModelProperty::Volume
                | ModelProperty::MeanPm25
                | ModelProperty::RunningSeconds
                | ModelProperty::TagUidText
                | ModelProperty::TagPageBack(_)
                | ModelProperty::FilterHoursMax(_)
                | ModelProperty::Text(_)
                | ModelProperty::Fixed(_)
                | ModelProperty::RadioCountry
                | ModelProperty::Areas,
                _,
            ) => return code::UNKNOWN,
            (ModelProperty::UsedHours | ModelProperty::SetUsedHours, WrittenValue::Int(n))
                if (0..=ranges::TAG_HOURS_MAX).contains(&n) =>
            {
                if !self.can_adjust_wear() {
                    return code::FAILED;
                }
                self.filter_set = u16::try_from(n).ok();
            }
            (ModelProperty::Country, WrittenValue::Int(n)) => self.country = Some(n),
            (ModelProperty::AirHold, WrittenValue::Int(n @ 0..)) => self.air_hold = n,
            (ModelProperty::Gestures, WrittenValue::Bool(b)) => self.gestures = b,
            (ModelProperty::Units, WrittenValue::Int(n)) if ranges::DISPLAY_UNITS.contains(&n) => {
                self.fahrenheit = n == *ranges::DISPLAY_UNITS.end();
                self.unit_unset = false;
            }
            (ModelProperty::Uv, WrittenValue::Bool(b)) => self.uv = b,
            (ModelProperty::Ionizer, WrittenValue::Bool(b)) => self.ionizer = b,
            _ => return code::BAD_VALUE,
        }
        code::OK
    }

    pub(super) fn value(self, field: ModelProperty, v: &DeviceState) -> Option<WireValue> {
        match field {
            ModelProperty::Index => self
                .coarse
                .filter(|n| ranges::COARSE.contains(n))
                .map(WireValue::Num),
            ModelProperty::Band => self
                .band
                .filter(|&b| b <= ranges::BAND_MAX)
                .map(|b| WireValue::Num(b.into())),
            ModelProperty::Gas => self
                .gas
                .filter(|&v| v <= ranges::GAS_INDEX_MAX)
                .map(WireValue::Num),
            ModelProperty::Gestures => Some(WireValue::Bool(self.gestures)),
            ModelProperty::Units if self.unit_unset => Some(WireValue::Int(-1)),
            ModelProperty::Units => Some(WireValue::Num(if self.fahrenheit { 2 } else { 1 })),
            ModelProperty::Plasma => Some(WireValue::Bool(self.plasma.runs(v.mode == SLEEP))),
            ModelProperty::Uv => Some(WireValue::Bool(self.uv)),
            ModelProperty::Ionizer => Some(WireValue::Bool(self.ionizer)),
            ModelProperty::FilterDays => self.filter_days.map(WireValue::Num),
            ModelProperty::FavoriteRpm if self.favorite_unset => Some(WireValue::Int(-1)),
            ModelProperty::FavoriteRpm => self.favorite_rpm.map(|(rpm, _)| WireValue::Num(rpm)),
            ModelProperty::FavoriteLevel if self.favorite_unset => Some(WireValue::Num(NO_LEVEL)),
            ModelProperty::FavoriteLevel => Some(WireValue::Num(match self.favorite_rpm {
                Some((_, false)) => NO_LEVEL,
                _ => v.favorite.into(),
            })),
            ModelProperty::SpeedBand => Some(WireValue::Num(self.speed_band.unwrap_or(1).into())),
            ModelProperty::ManualLevel => Some(WireValue::Num(v.preset.into())),
            ModelProperty::TagUid => self.tag.map(|tag| WireValue::Uid(tag.uid)),
            ModelProperty::TagPage(index) => self.tag?.page(index).map(WireValue::Page),
            ModelProperty::TagProduct => self
                .tag?
                .page(1)
                .map(|page| WireValue::Quoted(decimal(page))),
            ModelProperty::ResetCause => Some(WireValue::Num(self.reset_cause.into())),
            ModelProperty::Country => Some(WireValue::Int(self.country.unwrap_or(-1))),
            ModelProperty::RadioCountry => Some(WireValue::Num(self.radio_country)),
            ModelProperty::Fixed(n) => Some(WireValue::Int(n)),
            ModelProperty::PmBand => self.pm_band.map(|band| WireValue::Num(band.into())),
            ModelProperty::AirHold => Some(WireValue::Int(self.air_hold)),
            ModelProperty::Volume => self.cleaned.map(|c| WireValue::Int(c.0.cast_signed())),
            ModelProperty::RunningSeconds => {
                self.running_s.map(|s| WireValue::Int(s.cast_signed()))
            }
            ModelProperty::MeanPm25 => self.cleaned.map(|c| WireValue::Int(c.1.cast_signed())),
            ModelProperty::UsedHours => v.filter_hours.map(WireValue::Num),
            ModelProperty::SetUsedHours => None,
            ModelProperty::FilterHoursMax(hours) => Some(WireValue::Num(hours)),
            ModelProperty::TagUidText => self.tag.map(|tag| WireValue::UidText(tag.uid)),
            ModelProperty::TagPageBack(index) => self.tag?.page(index).map(|[a, b, c, d]| {
                // Last byte first.
                WireValue::Page([d, c, b, a])
            }),
            ModelProperty::Text(text) => Some(WireValue::Word(text)),
            ModelProperty::Areas => Some(WireValue::Word(
                match self.tag.and_then(|tag| tag.page(1)).map(decimal) {
                    Some(50) => AREAS_50,
                    _ => AREAS,
                },
            )),
        }
    }

    /// What a read gives without a tag. Reports leave these out.
    pub(super) const fn blank(field: ModelProperty) -> Option<WireValue> {
        match field {
            ModelProperty::TagUid => Some(WireValue::Uid([0; 7])),
            ModelProperty::TagUidText => Some(WireValue::UidText([0; 7])),
            ModelProperty::TagPage(_) | ModelProperty::TagPageBack(_) => {
                Some(WireValue::Page([0; 4]))
            }
            ModelProperty::TagProduct => Some(WireValue::Quoted(0)),
            _ => None,
        }
    }
}
