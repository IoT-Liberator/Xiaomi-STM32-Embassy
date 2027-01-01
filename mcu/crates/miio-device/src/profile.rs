//! Product-selected identity, report order and property semantics. The parser and
//! service 91 never need to infer a product from the incoming property numbers.
//! The tables of the models are made of these types; [`crate::Device`] is started with one.

mod model_state;
mod property;
pub mod ranges;

pub use model_state::{ModelState, Plasma, Tag};
pub use property::{Field, ModelProperty};

use crate::wire_value::WireValue;
use crate::{DeviceState, code};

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
    /// The BLE protocol revision is independent of the compiled MCU version.
    VersionThenBleRevision(u16, u16),
}

/// Property semantics independent of the boot announcement sequence.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// Stock v17 property formats, EEPROM fields and SET result codes.
    V17,
    /// Properties interpreted through the model's address bindings.
    Mapped,
}

/// Fault number exposed by the stock property, independent of events.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FaultEncoding {
    /// One prioritized code for motor, particle and climate faults.
    Priority,
    /// Particle and climate codes. Motor faults are separate.
    Sensor,
    /// A missing tag also contributes code 4 after the two sensor faults.
    SensorAndFilter,
}

/// Additional information requested alongside network status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioInfo {
    /// Ask for time while online.
    Clock,
    /// Ask for the MAC address.
    Mac,
    /// Ask for the region.
    Country,
    /// Ask for both MAC address and region.
    MacAndCountry,
}

/// How a factory radio receives boot, power and sensor announcements.
/// The negotiated service 91 session has its own delta protocol.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReportStyle {
    /// A separate mode or preset follows each power change.
    PowerMode,
    /// Single filter identity and fan speed band.
    Filter,
    /// Filter product, areas and coarse particle index.
    FilterDetails,
    /// Cloud-only particle measurements after fan warm-up.
    ParticleBand,
    /// Cloud snapshot includes the gas sensor.
    Gas,
    /// Report changed bindings without an appliance-specific startup, power or cloud burst.
    BoundChanges,
}

/// Delivery of unsolicited reports to an unextended host.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Notifications {
    /// Include local operation without the cloud.
    Always,
    /// Send only with a cloud connection.
    Cloud,
    /// As above, with the power notification before the door event.
    CloudOffFirst,
}

/// Product-specific properties in report order. A field may have multiple addresses.
pub type Bindings = &'static [(Address, Field)];

/// Common report fields and model additions in transmission order.
pub type Properties = (Bindings, Bindings);

/// Wire reply to a power-on request while a cover is open.
/// Electrical inhibition is unconditional and independent of this reply.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpenContactReply {
    /// Acknowledge the request while the interlock prevents motion.
    Acknowledge,
    /// Return the factory refusal code.
    Refuse,
}

/// A static MIIO description supplied by the application.
#[derive(Clone, Copy)]
pub struct Profile {
    /// Argument of the model announcement.
    pub model: &'static str,
    /// Identity lines.
    pub startup: Startup,
    /// Stock property formats and write semantics.
    pub dialect: Dialect,
    /// Stock fault property numbering.
    pub fault_encoding: FaultEncoding,
    /// Queries supported by the factory host.
    pub radio_info: RadioInfo,
    /// Quiet command poll interval with the factory host, in milliseconds.
    pub factory_poll_ms: u64,
    /// Factory poll interval while powered, when it differs from the idle interval.
    pub active_poll_ms: Option<u64>,
    /// Extra time reserved by a factory poll that carried a command.
    pub command_slot_ms: u64,
    /// Factory packet boundaries and sensor refresh policy.
    pub reporting: ReportStyle,
    /// Factory notification policy.
    pub notifications: Notifications,
    /// Report order and get/set bindings.
    pub properties: Properties,
    /// Addresses available to GET or SET but excluded from notifications.
    pub unreported: Bindings,
    /// Numeric controls selected with this product's speed profile.
    pub controls: ranges::Controls,
    /// Maximum valid tachometer reading on the stock wire.
    pub rpm_limit: u16,
    /// Whether a local display can act on its wire controls.
    pub display: bool,
    /// Wire brightness decreases as light output increases.
    pub inverted_brightness: bool,
    /// Maximum reported PM2.5.
    pub pm_limit: u16,
    /// Lower bound specific to the factory H44 radio field.
    pub h44_min: u16,
    /// Upper bound before applying the general display-independent wire limit.
    pub h44_max: u16,
    /// Maximum used filter hours.
    pub hours_limit: u16,
    /// Full life in whole days where the wire exposes the remaining days.
    pub filter_days_limit: Option<u16>,
    /// Respond to a start request with the factory refusal code while open.
    /// The motor interlock applies whatever the host acknowledgement says.
    pub open_contact_reply: OpenContactReply,
    /// Door open event where supported.
    pub door_opened_event: Option<Address>,
    /// Top-grille opening event on boards with a confirmed separate input.
    pub grille_opened_event: Option<Address>,
    /// Filter exhausted event.
    pub filter_spent_event: Option<Address>,
    /// Child lock notification.
    pub locked_key_event: Option<Address>,
    /// Stalled motor event.
    pub motor_stalled_event: Option<Address>,
    /// Toggle power, mode, fan level and filter reset actions.
    pub actions: [Option<Address>; 4],
    /// `down update_fw auto` and `down update_fw force` count as `down update_fw`.
    pub takes_update_words: bool,
}

impl Profile {
    /// Fields that can be sent in a change notification.
    pub(super) fn reports(&self) -> impl Iterator<Item = &'static (Address, Field)> {
        let (base, extra) = self.properties;
        base.iter()
            .chain(extra)
            .filter(|(_, field)| self.supports(*field))
    }

    const fn supports(&self, field: Field) -> bool {
        self.display
            || !matches!(
                field,
                Field::Brightness
                    | Field::DisplayOn
                    | Field::ModelSpecific(ModelProperty::Units)
                    | Field::Stored((15, 12))
            )
    }

    /// Set display availability from the application declaration.
    #[must_use]
    pub const fn with_display(mut self, display: bool) -> Self {
        self.display = display;
        self
    }

    /// Resolve aliases for both reads and writes.
    #[must_use]
    pub fn field(&self, id: Address) -> Option<Field> {
        self.reports()
            .chain(self.unreported)
            .find(|(key, field)| *key == id && self.supports(*field))
            .map(|(_, f)| *f)
    }

    /// The same mapping converts brightness in either direction.
    #[must_use]
    pub const fn brightness(&self, level: u8) -> u8 {
        if self.inverted_brightness {
            self.controls.brightness_max.saturating_sub(level)
        } else {
            level
        }
    }

    /// Apply the H44-specific radio field bounds before the general PM2.5 cap.
    #[must_use]
    pub fn h44_pm25(&self, value: u16) -> u16 {
        value.max(self.h44_min).min(self.h44_max)
    }

    fn pm25_limit(&self, view: &DeviceState) -> u16 {
        if self.dialect == Dialect::V17 && view.pm25_wide {
            ranges::WIDE_PM25_MAX
        } else {
            self.pm_limit
        }
    }

    fn temperatures(&self) -> core::ops::RangeInclusive<i16> {
        if self.dialect == Dialect::V17 {
            -400..=1250
        } else {
            -300..=1000
        }
    }

    fn target_rpm_max(&self) -> u16 {
        if self.dialect == Dialect::V17 {
            3000
        } else {
            2000
        }
    }

    pub(super) fn read(&self, id: Address, v: &DeviceState) -> Result<WireValue, i32> {
        let field = self.field(id).ok_or(code::NOT_FOUND)?;
        let value = self.value(field, v);
        let value = value.or_else(|| match field {
            Field::ModelSpecific(extra) => ModelState::blank(extra),
            _ => None,
        });
        value.ok_or(code::FAILED)
    }

    pub(super) fn value(&self, field: Field, v: &DeviceState) -> Option<WireValue> {
        use Field::{
            Brightness, Buzzer, ChildLock, Door, Fault, Favorite, FilterHours, FilterLife,
            Humidity, Mode, MotorRpm, Pm25, Power, Preset, TargetRpm, Temperature,
        };
        let v17 = self.dialect == Dialect::V17;
        match field {
            Fault if v17 && v.fault > 5 => None,
            Mode if v17 && v.mode > self.controls.mode_max() => None,
            Preset if v17 && !self.controls.manual_accepts(v.preset) => None,
            Brightness if v17 && v.brightness > self.controls.brightness_max => None,
            Favorite if v17 => v
                .v17
                .favorite_index
                .filter(|&index| index <= self.controls.favorite_level_max)
                .or_else(|| (v.favorite <= self.controls.favorite_level_max).then_some(v.favorite))
                .map(|index| WireValue::Num(index.into())),
            Field::Null => Some(WireValue::Null),
            Field::StallFault => Some(WireValue::Num(v.service91.faults & 2)),
            Field::TemperatureTenths => v.temp_deci.map(|t| WireValue::Int(t.into())),
            Field::Stored((s, p)) => crate::properties_v17::value(s, p, &v.v17),
            Field::DisplayOn => (v.brightness <= self.controls.brightness_max).then_some(
                WireValue::Bool(v.brightness != self.controls.brightness_max),
            ),
            Power => Some(WireValue::Bool(v.power)),
            Fault => Some(WireValue::Num(v.fault.into())),
            Mode => Some(WireValue::Num(v.mode.into())),
            Preset => Some(WireValue::Num(v.preset.into())),
            // The mapped level property reports the last index for an
            // erased slot. A raw RPM contract resolves its own preset above.
            Favorite if v.model_state.favorite_unset => {
                Some(WireValue::Num(self.controls.favorite_level_max.into()))
            }
            Favorite => Some(WireValue::Num(v.favorite.into())),
            Pm25 => v.pm25.map(|pm| WireValue::Num(pm.min(self.pm25_limit(v)))),
            Humidity => v
                .humidity
                .filter(|&h| h <= ranges::PERCENT_MAX)
                .map(|h| WireValue::Num(h.into())),
            Temperature => v
                .temp_deci
                .filter(|t| self.temperatures().contains(t))
                .map(WireValue::Deci),
            FilterLife => v
                .filter_life
                .filter(|&n| n <= ranges::PERCENT_MAX)
                .map(|n| WireValue::Num(n.into())),
            FilterHours => v
                .filter_hours
                .filter(|&h| h <= self.hours_limit)
                .map(WireValue::Num),
            Buzzer => Some(WireValue::Bool(v.buzzer)),
            ChildLock => Some(WireValue::Bool(v.child_lock)),
            Brightness => Some(WireValue::Num(v.brightness.into())),
            MotorRpm => v
                .motor_rpm
                .filter(|&rpm| rpm <= self.rpm_limit)
                .map(WireValue::Num),
            TargetRpm => v
                .motor_set_rpm
                .filter(|&rpm| rpm <= self.target_rpm_max())
                .map(WireValue::Num),
            Door => Some(WireValue::Bool(v.door_open)),
            Field::ModelSpecific(extra) => v.model_state.value(extra, v),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::V17_FIXTURE;

    #[test]
    fn boot_order_does_not_select_property_semantics() {
        let v17_with_version_first = Profile {
            startup: Startup::VersionFirst {
                echo_off: false,
                ble: Some(1182),
            },
            ..V17_FIXTURE
        };
        let mapped_with_ble_first = Profile {
            dialect: Dialect::Mapped,
            ..V17_FIXTURE
        };
        let state = DeviceState {
            pm25: Some(900),
            pm25_wide: true,
            ..DeviceState::default()
        };
        assert!(matches!(
            v17_with_version_first.read((3, 6), &state),
            Ok(WireValue::Num(900))
        ));
        assert!(matches!(
            mapped_with_ble_first.read((3, 6), &state),
            Ok(WireValue::Num(600))
        ));
    }
}
