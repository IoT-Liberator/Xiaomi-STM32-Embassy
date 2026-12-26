//! Product-selected identity, report order and property semantics. The parser and
//! service 91 never need to infer a product from the incoming property numbers.
//! The tables of the models are made of these types; [`crate::Device`] is started with one.

mod model_state;
mod property;

pub use model_state::{Plasma, ProductData, Tag};
pub use property::{Extra, Field};

use crate::wire_value::Spell;
use crate::{View, code};

/// Wire addresses. Properties, actions and events have separate namespaces.
pub type Address = (u16, u16);

/// Boot announcement sequence. A missing version skips only the version line.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Startup {
    /// Model, BLE product ID, MCU version.
    BleBeforeVersion(u16),
    /// Optional preamble, model, MCU version, optional BLE product ID.
    VersionFirst {
        /// Emit the echo control line before the model.
        echo_off: bool,
        /// Some modules have no BLE announcement.
        ble: Option<u16>,
    },
}

/// Product-specific properties in report order. A field may have multiple addresses.
pub type Bindings = &'static [(Address, Field)];

/// Common report fields and model additions in transmission order.
pub type Properties = (Bindings, Bindings);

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
    /// Fields that can be sent in a change notification.
    pub(super) fn reports(&self) -> impl Iterator<Item = &'static (Address, Field)> {
        let (base, extra) = self.properties;
        base.iter().chain(extra)
    }

    /// Resolve aliases for both reads and writes.
    #[must_use]
    pub fn field(&self, id: Address) -> Option<Field> {
        self.reports()
            .chain(self.quiet)
            .find(|(key, _)| *key == id)
            .map(|(_, f)| *f)
    }

    /// Whether the model uses the 3H property formats and EEPROM settings.
    #[must_use]
    pub const fn uses_mb3_properties(&self) -> bool {
        matches!(self.startup, Startup::BleBeforeVersion(_))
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
        let mb3 = self.uses_mb3_properties();
        match field {
            Fault if mb3 && v.fault > 5 => None,
            Mode if mb3 && v.mode > 3 => None,
            Preset if mb3 && !(1..=3).contains(&v.preset) => None,
            Brightness if mb3 && v.brightness > 2 => None,
            Favorite if mb3 => v
                .ext
                .favorite_index
                .filter(|&index| index <= 14)
                .or_else(|| (v.favorite <= 14).then_some(v.favorite))
                .map(|index| Spell::Num(index.into())),
            Pm25 if mb3 && v.pm25_wide => v.pm25.map(|pm| Spell::Num(pm.min(1000))),
            Temperature if mb3 => v
                .temp_deci
                .filter(|t| (-400..=1250).contains(t))
                .map(Spell::Deci),
            Field::Stored((s, p)) => crate::mb3::ext_value(s, p, &v.ext),
            Field::DisplayOn => (v.brightness <= 2).then_some(Spell::Bool(v.brightness != 2)),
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
            TargetRpm => v
                .motor_set_rpm
                .filter(|&rpm| rpm <= if mb3 { 3000 } else { 2000 })
                .map(Spell::Num),
            Door => Some(Spell::Bool(v.door_open)),
            Field::Product(extra) => v.product.value(extra, v),
        }
    }
}

/// The 3H.
pub const MB3: Profile = Profile {
    model: "zhimi.airpurifier.mb3",
    startup: Startup::BleBeforeVersion(super::BLE_PRODUCT),
    properties: (crate::mb3::REPORT, &[]),
    quiet: crate::mb3::QUIET,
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
