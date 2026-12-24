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
    #[cfg(feature = "product-io")]
    Product(Extra),
}

/// Additional values kept out of the v17 wire cache.
#[cfg(feature = "product-io")]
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
}

/// Only the application owns device I/O. Auxiliary requests are simulation
/// state and never touch electrical outputs.
#[cfg(feature = "product-io")]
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
    /// Simulated plasma request.
    pub plasma: bool,
    /// Simulated UV request.
    pub uv: bool,
    /// Simulated ionizer request.
    pub ionizer: bool,
    /// Days left at the lowest wear.
    pub filter_days: Option<u16>,
    /// No readable filter tag on a board that needs one.
    pub filter_missing: bool,
    /// An open contact refuses to switch on.
    pub power_refused: bool,
}

#[cfg(feature = "product-io")]
impl ProductData {
    /// Apply a typed write from the selected profile.
    pub fn write(&mut self, field: Extra, value: super::Scalar) -> i32 {
        use super::Scalar;
        match (field, value) {
            (Extra::Index | Extra::Band | Extra::Gas | Extra::FilterDays, _) => {
                return code::NOT_WRITABLE;
            }
            (Extra::Gestures, Scalar::Bool(b)) => self.gestures = b,
            (Extra::Units, Scalar::Int(n @ 1..=2)) => self.fahrenheit = n == 2,
            (Extra::Plasma, Scalar::Bool(b)) => self.plasma = b,
            (Extra::Uv, Scalar::Bool(b)) => self.uv = b,
            (Extra::Ionizer, Scalar::Bool(b)) => self.ionizer = b,
            _ => return code::BAD_VALUE,
        }
        code::OK
    }

    fn value(self, field: Extra) -> Option<Spell> {
        match field {
            Extra::Index => self
                .coarse
                .filter(|n| (1..=100).contains(n))
                .map(Spell::Num),
            Extra::Band => self.band.filter(|&b| b <= 5).map(|b| Spell::Num(b.into())),
            Extra::Gas => self.gas.filter(|&v| v <= 500).map(Spell::Num),
            Extra::Gestures => Some(Spell::Bool(self.gestures)),
            Extra::Units => Some(Spell::Num(if self.fahrenheit { 2 } else { 1 })),
            Extra::Plasma => Some(Spell::Bool(self.plasma)),
            Extra::Uv => Some(Spell::Bool(self.uv)),
            Extra::Ionizer => Some(Spell::Bool(self.ionizer)),
            Extra::FilterDays => self.filter_days.map(Spell::Num),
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
    #[cfg(feature = "product-io")]
    pub grille: Option<Address>,
    /// Filter exhausted event.
    pub spent: Address,
    /// Child lock notification.
    pub locked: Address,
    /// Stalled motor event.
    pub stalled: Option<Address>,
    /// Toggle power, mode and fan level actions.
    pub actions: [Option<Address>; 3],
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
        self.value(field, v).ok_or(code::FAILED)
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
            #[cfg(feature = "product-io")]
            Field::Product(extra) => v.product.value(extra),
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
    #[cfg(feature = "product-io")]
    grille: None,
    spent: (9, 1),
    locked: (8, 1),
    stalled: None,
    actions: [Some((8, 1)), Some((8, 2)), None],
    update_words: false,
};
