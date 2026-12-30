//! Product-selected identity, report order and property semantics. The parser and
//! service 91 never need to infer a product from the incoming property numbers.
//! The tables of the models are made of these types; [`crate::Device`] is started with one.

mod model_state;
mod property;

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
    /// Particle, climate and missing-filter codes. Motor faults are separate.
    Sensor,
}

/// Additional information requested alongside network status.
#[derive(Clone, Copy, PartialEq, Eq)]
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

/// A static MIIO description supplied by the application.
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
    /// Maximum valid tachometer reading on the stock wire.
    pub rpm_limit: u16,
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
    /// Door open event where supported.
    pub door_opened_event: Option<Address>,
    /// Top-grille opening event on boards with a confirmed separate input.
    pub grille_opened_event: Option<Address>,
    /// Filter exhausted event.
    pub filter_spent_event: Address,
    /// Child lock notification.
    pub locked_key_event: Address,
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
        base.iter().chain(extra)
    }

    /// Resolve aliases for both reads and writes.
    #[must_use]
    pub fn field(&self, id: Address) -> Option<Field> {
        self.reports()
            .chain(self.unreported)
            .find(|(key, _)| *key == id)
            .map(|(_, f)| *f)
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
            Mode if v17 && v.mode > 3 => None,
            Preset if v17 && !(1..=3).contains(&v.preset) => None,
            Brightness if v17 && v.brightness > 2 => None,
            Favorite if v17 => v
                .values_3h
                .favorite_index
                .filter(|&index| index <= 14)
                .or_else(|| (v.favorite <= 14).then_some(v.favorite))
                .map(|index| WireValue::Num(index.into())),
            Pm25 if v17 && v.pm25_wide => v.pm25.map(|pm| WireValue::Num(pm.min(1000))),
            Temperature if v17 => v
                .temp_deci
                .filter(|t| (-400..=1250).contains(t))
                .map(WireValue::Deci),
            Field::Stored((s, p)) => crate::properties_3h::value_3h(s, p, &v.values_3h),
            Field::DisplayOn => (v.brightness <= 2).then_some(WireValue::Bool(v.brightness != 2)),
            Power => Some(WireValue::Bool(v.power)),
            Fault => Some(WireValue::Num(v.fault.into())),
            Mode => Some(WireValue::Num(v.mode.into())),
            Preset => Some(WireValue::Num(v.preset.into())),
            Favorite => Some(WireValue::Num(v.favorite.into())),
            Pm25 => v.pm25.map(|pm| WireValue::Num(pm.min(self.pm_limit))),
            Humidity => v
                .humidity
                .filter(|&h| h <= 100)
                .map(|h| WireValue::Num(h.into())),
            Temperature => v
                .temp_deci
                .filter(|t| (-300..=1000).contains(t))
                .map(WireValue::Deci),
            FilterLife => v
                .filter_life
                .filter(|&n| n <= 100)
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
                .filter(|&rpm| rpm <= if v17 { 3000 } else { 2000 })
                .map(WireValue::Num),
            Door => Some(WireValue::Bool(v.door_open)),
            Field::ModelSpecific(extra) => v.model_state.value(extra, v),
        }
    }
}

/// The 3H.
pub const MB3: Profile = Profile {
    model: "zhimi.airpurifier.mb3",
    radio_info: RadioInfo::Clock,
    factory_poll_ms: 180,
    command_slot_ms: 100,
    active_poll_ms: None,
    reporting: ReportStyle::PowerMode,
    notifications: Notifications::Always,
    startup: Startup::BleBeforeVersion(super::BLE_PRODUCT),
    dialect: Dialect::V17,
    fault_encoding: FaultEncoding::Priority,
    properties: (crate::properties_3h::REPORT, &[]),
    unreported: crate::properties_3h::QUIET,
    rpm_limit: 3000,
    inverted_brightness: true,
    pm_limit: 600,
    h44_min: 0,
    h44_max: 600,
    hours_limit: 10000,
    door_opened_event: Some((9, 2)),
    grille_opened_event: None,
    filter_spent_event: (9, 1),
    locked_key_event: (8, 1),
    motor_stalled_event: None,
    actions: [Some((8, 1)), Some((8, 2)), None, None],
    takes_update_words: false,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_order_does_not_select_property_semantics() {
        let v17_with_version_first = Profile {
            startup: Startup::VersionFirst {
                echo_off: false,
                ble: Some(crate::BLE_PRODUCT),
            },
            ..MB3
        };
        let mapped_with_ble_first = Profile {
            dialect: Dialect::Mapped,
            ..MB3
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
