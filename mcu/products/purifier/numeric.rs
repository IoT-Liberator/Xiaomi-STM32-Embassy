//! Numeric purifier property maps, radio identities and report timing.
//! Bindings are independent of the UART adapter and local presentation.

/// Direct Favorite accepts a wider range than the Auto curve endpoints.
/// The radio and the final clock supervisor must use identical limits.
pub const DIRECT_FAVORITE_RPM: core::ops::RangeInclusive<i32> = 300..=2200;

/// How the numeric host addresses Favorite and other product functions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PropertyLayout {
    /// Direct Favorite RPM and a separate display enable switch.
    DirectRpm,
    /// Indexed Favorite levels and numeric actions.
    Indexed,
}

/// Factory numeric addresses shared by both UART adapters. Grouping and
/// scheduling may differ, but a property's meaning does not depend on I/O.
#[allow(missing_docs)]
pub mod address {
    use miio_device::profile::Address;

    pub const POWER: Address = (2, 1);
    pub const FAULT: Address = (2, 2);
    pub const MODE: Address = (2, 4);
    pub const HUMIDITY: Address = (3, 1);
    pub const PM25: Address = (3, 4);
    pub const TEMPERATURE: Address = (3, 7);
    pub const FILTER_LIFE: Address = (4, 1);
    pub const FILTER_HOURS: Address = (4, 3);
    pub const FILTER_DAYS: Address = (4, 4);
    pub const BUZZER: Address = (6, 1);
    pub const DISPLAY_ENABLE: Address = (7, 1);
    pub const DIRECT_BRIGHTNESS: Address = (7, 2);
    pub const CHILD_LOCK: Address = (8, 1);
    pub const MOTOR_RPM: Address = (9, 1);
    pub const FAVORITE_RPM: Address = (9, 3);
    pub const DIRECT_COUNTDOWN: Address = (9, 4);
    pub const COUNTRY: Address = (9, 10);
    pub const FAVORITE_LEVEL: Address = (9, 11);
    pub const INDEXED_COUNTDOWN: Address = (11, 4);
    pub const INDEXED_BRIGHTNESS: Address = (13, 2);
    pub const UNITS: Address = (14, 1);
}

use miio_device::profile::{Bindings, Field::*, ModelProperty};

const COMMON: Bindings = &[
    (address::POWER, Power),
    (address::MODE, Mode),
    (address::PM25, Pm25),
    (address::FILTER_LIFE, FilterLife),
    (address::FILTER_HOURS, FilterHours),
    (address::BUZZER, Buzzer),
    (address::CHILD_LOCK, ChildLock),
    (address::MOTOR_RPM, MotorRpm),
];

const DIRECT: Bindings = &[
    (address::FAULT, Null),
    (
        address::FAVORITE_RPM,
        ModelSpecific(ModelProperty::FavoriteRpm),
    ),
    (address::DIRECT_BRIGHTNESS, Brightness),
];

const INDEXED: Bindings = &[
    (address::FAULT, StallFault),
    (address::HUMIDITY, Humidity),
    (address::TEMPERATURE, TemperatureTenths),
    (
        address::FILTER_DAYS,
        ModelSpecific(ModelProperty::FilterDays),
    ),
    (address::FAVORITE_LEVEL, Favorite),
    (address::INDEXED_BRIGHTNESS, Brightness),
    (address::UNITS, ModelSpecific(ModelProperty::Units)),
];

/// Factory GETs and reports use whole °C and percent RH. In particular,
/// a negative temperature is truncated toward zero on either UART adapter.
#[must_use]
pub const fn factory_climate(temp_decic: i16, rh_permille: u16) -> (i16, u8) {
    (temp_decic / 10, (rh_permille / 10) as u8)
}

/// Polling and report delays common to the direct RPM protocol.
pub mod direct {
    /// Time between clock requests.
    pub const CLOCK_INTERVAL_MS: u64 = 30_000;
    /// Clock reply timeout.
    pub const CLOCK_REPLY_MS: u64 = 100;
    /// Poll after a metadata response.
    pub const METADATA_POLL_MS: u64 = 80;
    /// Poll after sending a property report.
    pub const REPORT_POLL_MS: u64 = 60;
}

/// Early command polls and separate filter reports in the indexed protocol.
pub mod indexed {
    /// The first command poll precedes the identity exchange.
    pub const FIRST_POLL_MS: u64 = 50;
    /// Poll cadence during the identity delay.
    pub const EARLY_POLL_MS: u64 = 510;
    /// Delay for the Off report. Drive inhibition remains immediate.
    pub const POWER_OFF_REPORT_MS: u64 = 20;
    /// Separate filter fields from the first status report.
    pub const FILTER_DELAY_MS: u64 = 40;
    /// Repeat filter fields if a command poll overlaps this window.
    pub const FILTER_OVERLAP_MS: u64 = 60;
    /// Delay before repeating the filter group.
    pub const FILTER_REPEAT_MS: u64 = 240;
}

/// Numeric property map, wire identity and factory session timing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProtocolProfile {
    /// Numeric property addresses, value formats and supported actions.
    pub properties: PropertyLayout,
    /// Delay from controller startup to the identity exchange, in milliseconds.
    pub announce_ms: u64,
    /// Delay after a normal radio reply before the next command poll, in milliseconds.
    pub poll_ms: u64,
    /// Delay from a power request to its on-state radio notification, in milliseconds.
    pub power_on_report_ms: u64,
    /// First network check and interval between checks, in milliseconds.
    pub first_network_ms: u16,
    /// Time between network checks.
    pub network_interval_ms: u16,
    /// Delay and repeat interval for a two-part cloud snapshot, in ms.
    /// A single snapshot is sent immediately when this is absent.
    pub cloud_snapshot_ms: Option<(u16, u16)>,
    /// Ask the radio for its region before the first network check.
    pub request_country: bool,
    /// Duration of the startup PM placeholder in unsolicited reports, in milliseconds.
    pub report_warmup_ms: u64,
    /// Identity expected by the radio.
    pub radio_id: &'static str,
    /// BLE product and protocol version in the reference dialogue.
    pub ble: (u16, u16),
    /// MCU revision exercised in simulation.
    pub stock_version: &'static str,
}

/// The supported exchanges using the numeric address layout.
///
/// Choosing a session is a wire contract. The factory schedule and the slot
/// session differ in which operations they implement and when they report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Session {
    /// Factory startup and periodic reports, including the layout's
    /// countdown, display enable, region echo or reset-filter operations.
    Factory(&'static ProtocolProfile),
    /// Poll/ack exchange and notifications for the supported bound fields.
    Buffered(&'static NumericProperties),
}

impl Session {
    /// Full model token announced to the host.
    pub const fn radio_id(self) -> &'static str {
        match self {
            Self::Factory(profile) => profile.radio_id,
            Self::Buffered(profile) => profile.radio_id,
        }
    }
}

pub use miio_device::profile::RadioInfo;

/// Numeric addresses hosted by the slot session. Reports carry changed bound
/// properties. Countdown, separate display enable, region echo, factory
/// reset-filter and periodic factory snapshots are outside this contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NumericProperties {
    /// Selects the available property meanings and Favorite representation.
    pub properties: PropertyLayout,
    /// Full model token announced to the host.
    pub radio_id: &'static str,
    /// BLE product and protocol revision announced at startup.
    pub ble: (u16, u16),
    /// Foreground command poll period in milliseconds.
    pub poll_ms: u64,
    /// Which radio metadata the slot session requests.
    pub radio_info: RadioInfo,
}

impl NumericProperties {
    /// Resolve Favorite validation and the maximum filter days against the
    /// appliance's speed table and installed filter rating.
    #[must_use]
    pub const fn bind(self, product: &crate::Product) -> miio_device::profile::Profile {
        use miio_device::profile::{
            Dialect, FaultEncoding, Notifications, Profile, ReportStyle, Startup, ranges::Controls,
        };

        let (bindings, favorite_rpm, filter_days_limit, actions) = match self.properties {
            PropertyLayout::DirectRpm => (
                DIRECT,
                Some((
                    *DIRECT_FAVORITE_RPM.start() as u16,
                    *DIRECT_FAVORITE_RPM.end() as u16,
                )),
                None,
                [None; 4],
            ),
            PropertyLayout::Indexed => (
                INDEXED,
                None,
                Some(product.filter_lifetime.whole_days()),
                [Some((2, 1)), Some((9, 1)), None, None],
            ),
        };
        Profile {
            model: self.radio_id,
            startup: Startup::VersionThenBleRevision(self.ble.0, self.ble.1),
            dialect: Dialect::Mapped,
            fault_encoding: FaultEncoding::Sensor,
            factory_poll_ms: self.poll_ms,
            active_poll_ms: None,
            command_slot_ms: 0,
            radio_info: self.radio_info,
            reporting: ReportStyle::BoundChanges,
            notifications: Notifications::Always,
            properties: (COMMON, bindings),
            unreported: &[],
            controls: Controls {
                manual_levels: None,
                favorite_level_max: product.motor.favorite_rpm.len().saturating_sub(1) as u8,
                favorite_rpm,
                brightness_max: purifier_core::BRIGHTNESS_MAX,
            },
            rpm_limit: u16::MAX,
            display: true,
            inverted_brightness: false,
            pm_limit: u16::MAX,
            h44_min: 0,
            h44_max: u16::MAX,
            hours_limit: u16::MAX,
            filter_days_limit,
            open_contact_reply: miio_device::profile::OpenContactReply::Acknowledge,
            door_opened_event: None,
            grille_opened_event: None,
            filter_spent_event: None,
            locked_key_event: None,
            motor_stalled_event: None,
            actions,
            takes_update_words: false,
        }
    }
}

#[cfg(mb4)]
pub use crate::catalogue::mb4::protocol::PROFILE as MB4;
#[cfg(mb4a)]
pub use crate::catalogue::mb4a::protocol::PROFILE as MB4A;
#[cfg(rmb1)]
pub use crate::catalogue::rmb1::protocol::PROFILE as RMB1;

#[cfg(all(test, mb3))]
mod tests {
    use super::*;
    use miio_device::profile::{ReportStyle, Startup};

    const NUMERIC: NumericProperties = NumericProperties {
        properties: PropertyLayout::DirectRpm,
        radio_id: "example.airpurifier.numeric",
        ble: (2819, 1234),
        poll_ms: 173,
        radio_info: RadioInfo::Country,
    };

    #[test]
    fn buffered_schedule_binds_only_its_declared_property_contract() {
        let product = &crate::catalogue::mb3::PRODUCT;
        let direct = NUMERIC.bind(product);
        assert_eq!(Session::Buffered(&NUMERIC).radio_id(), direct.model);
        assert!(matches!(
            direct.startup,
            Startup::VersionThenBleRevision(2819, 1234)
        ));
        assert_eq!(direct.factory_poll_ms, 173);
        assert!(matches!(direct.reporting, ReportStyle::BoundChanges));
        assert_eq!(direct.radio_info, RadioInfo::Country);

        assert_eq!(direct.controls.favorite_rpm, Some((300, 2200)));
        assert!(direct.field(address::FAVORITE_RPM).is_some());
        assert_eq!(direct.field(address::FAVORITE_LEVEL), None);
        assert_eq!(direct.field(address::DIRECT_COUNTDOWN), None);
        assert_eq!(direct.field(address::DISPLAY_ENABLE), None);
        assert_eq!(direct.field(address::COUNTRY), None);
        assert!(direct.field(address::DIRECT_BRIGHTNESS).is_some());
        assert_eq!(
            direct.with_display(false).field(address::DIRECT_BRIGHTNESS),
            None
        );

        let indexed = NumericProperties {
            properties: PropertyLayout::Indexed,
            ..NUMERIC
        }
        .bind(product);
        assert!(indexed.field(address::FAVORITE_LEVEL).is_some());
        assert_eq!(indexed.field(address::FAVORITE_RPM), None);
        assert_eq!(indexed.field(address::INDEXED_COUNTDOWN), None);
        assert_eq!(indexed.controls.favorite_rpm, None);
        assert_eq!(
            usize::from(indexed.controls.favorite_level_max) + 1,
            product.motor.favorite_rpm.len()
        );
    }
}
