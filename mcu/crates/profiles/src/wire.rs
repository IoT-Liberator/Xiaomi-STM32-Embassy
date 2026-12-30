//! Host-testable MIIO bindings for the shared controls. A board supplies its own
//! hardware-specific capabilities and storage. No automatic OTA commands are issued.
use miio_device::profile::{
    Bindings, Dialect, FaultEncoding,
    Field::{
        Brightness, Buzzer, ChildLock, Door, Fault, Favorite, FilterHours, FilterLife, Humidity,
        Mode, MotorRpm, Pm25, Power, Preset, TargetRpm, Temperature,
    },
    Notifications, Profile, RadioInfo, ReportStyle,
    Startup::VersionFirst,
    ranges::Controls,
};
use miio_device::profile::{Field::ModelSpecific, ModelProperty};
use purifier_core::profile::SpeedProfile;

/// Air treatment fitted to the appliance, independent of the panel and UART map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Treatment {
    /// Ionizer stage.
    pub ionizer: bool,
    /// Plasma stage.
    pub plasma: bool,
    /// UV lamp.
    pub uv: bool,
}

impl Treatment {
    /// Filtration without an additional treatment stage.
    pub const NONE: Self = Self {
        ionizer: false,
        plasma: false,
        uv: false,
    };
}

/// Independent radio, drive and controller contracts selected at registration.
/// See `calibration.rs` for the conversion of per-unit speeds to drive demand.
pub struct Product {
    /// Key shared with the board and transfer format.
    pub model: crate::Model,
    /// Stock UART dialect.
    pub wire: Profile,
    /// Electrical drive and safety envelope, independent of wire units.
    pub motor: crate::motor::MotorProfile,
    /// Fitted stages. Their enable settings can change at runtime.
    pub treatment: Treatment,
    /// Nominal controller speeds.
    pub speeds: &'static SpeedProfile,
}

impl Product {
    /// MIIO 10:9 reports a whole-Hz command converted back to nominal RPM.
    /// Mapped target fields preserve the accepted RPM even when a timer
    /// truncates it. Neither encoding changes controller feedback.
    #[must_use]
    pub fn reported_target(&self, rpm: u16) -> u16 {
        use purifier_core::profile::Rpm;
        match self.wire.dialect {
            Dialect::V17 => Rpm::new(rpm).map_or(0, Rpm::whole_hz_rpm),
            Dialect::Mapped => rpm,
        }
    }

    /// Factory air-band properties. Only the original 13:8 encoding uses
    /// narrower middle bins. Neither field participates in motor control.
    #[must_use]
    pub fn reported_bands(
        &self,
        air: purifier_core::profile::AirSample,
    ) -> (Option<u8>, Option<u8>) {
        use purifier_core::{indicator, profile::coarse_band};
        let limits = if matches!(
            self.wire.field((13, 8)),
            Some(ModelSpecific(ModelProperty::PmBand))
        ) {
            [20, 35, 40, 55, 150]
        } else {
            indicator::AIR_QUALITY_PM25_LIMITS
        };
        let fine = air.pm25.map(|pm| indicator::band(pm, limits));
        let combined = if matches!(
            self.wire.field((3, 8)),
            Some(ModelSpecific(ModelProperty::Index))
        ) {
            fine.max(coarse_band(air.coarse).and_then(|b| u8::try_from(b).ok()))
        } else {
            fine
        };
        (combined, fine)
    }
}

/// Wire and factory settings of the 3H.
pub static MB3: Product = Product {
    model: crate::Model::Mb3,
    motor: crate::motor::MB3,
    treatment: Treatment::NONE,
    wire: Profile {
        controls: controls(&crate::MB3, false),
        ..miio_device::profile::MB3
    },
    speeds: &crate::MB3,
};

/// Profile selected by the build's model.
#[must_use]
pub const fn product(model: crate::Model) -> &'static Product {
    use crate::Model;
    match model {
        Model::Mb3 => &MB3,
        Model::Meb1 => &MEB1,
        Model::Mb5 => &MB5,
        Model::Vb4 => &VB4,
        Model::Za1 => &ZA1,
    }
}

const PM25_AT_3_4: Bindings = &[
    ((2, 1), Power),
    ((2, 2), Fault),
    ((2, 4), Mode),
    ((3, 1), Humidity),
    ((3, 4), Pm25),
    ((3, 7), Temperature),
    ((4, 1), FilterLife),
    ((4, 3), FilterHours),
    ((6, 1), Buzzer),
    ((8, 1), ChildLock),
    ((9, 1), MotorRpm),
    ((13, 2), Brightness),
];
const FOUR: Bindings = &[
    ((2, 5), ModelSpecific(ModelProperty::SpeedBand)),
    ((9, 4), TargetRpm),
    ((9, 5), ModelSpecific(ModelProperty::FavoriteLevel)),
    ((9, 6), Door),
    ((9, 9), ModelSpecific(ModelProperty::ManualLevel)),
    ((2, 6), ModelSpecific(ModelProperty::Ionizer)),
    ((14, 1), ModelSpecific(ModelProperty::Units)),
    ((4, 4), ModelSpecific(ModelProperty::FilterDays)),
    ((9, 2), ModelSpecific(ModelProperty::FavoriteRpm)),
    ((12, 1), ModelSpecific(ModelProperty::TagUid)),
];
const PRO: Bindings = &[
    FOUR[0],
    FOUR[1],
    FOUR[2],
    FOUR[3],
    FOUR[4],
    ((15, 1), ModelSpecific(ModelProperty::FavoriteLevel)),
    ((2, 6), ModelSpecific(ModelProperty::Ionizer)),
    ((14, 1), ModelSpecific(ModelProperty::Units)),
    ((3, 8), ModelSpecific(ModelProperty::Index)),
    ((3, 9), ModelSpecific(ModelProperty::Band)),
    ((4, 4), ModelSpecific(ModelProperty::FilterDays)),
    ((9, 2), ModelSpecific(ModelProperty::FavoriteRpm)),
    ((12, 1), ModelSpecific(ModelProperty::TagUid)),
    ((12, 3), ModelSpecific(ModelProperty::TagProduct)),
];
const ELITE: Bindings = &[
    ((2, 5), Preset),
    ((14, 1), Favorite),
    ((3, 8), ModelSpecific(ModelProperty::Index)),
    ((3, 9), ModelSpecific(ModelProperty::Band)),
    ((2, 6), ModelSpecific(ModelProperty::Plasma)),
    ((2, 7), ModelSpecific(ModelProperty::Uv)),
    ((15, 1), ModelSpecific(ModelProperty::Units)),
];

/// Read but never reported. On 4, tag page 5 is hex as well.
const FOUR_QUIET: Bindings = &[
    ((12, 2), ModelSpecific(ModelProperty::TagPage(0))),
    ((12, 3), ModelSpecific(ModelProperty::TagPage(1))),
    ((12, 4), ModelSpecific(ModelProperty::TagPage(2))),
    ((12, 5), ModelSpecific(ModelProperty::TagPage(3))),
    ((9, 8), ModelSpecific(ModelProperty::ResetCause)),
    ((9, 10), ModelSpecific(ModelProperty::Country)),
    ((11, 3), ModelSpecific(ModelProperty::PmBand)),
    ((11, 4), ModelSpecific(ModelProperty::AirHold)),
    ((10, 1), ModelSpecific(ModelProperty::UsedHours)),
    ((11, 1), ModelSpecific(ModelProperty::Volume)),
    ((11, 2), ModelSpecific(ModelProperty::MeanPm25)),
    ((9, 11), ModelSpecific(ModelProperty::Fixed(0))),
];
/// Elite: areas for its fifteen favorite levels.
const ELITE_AREAS: &str =
    "7~13,11~19,14~24,16~28,19~33,22~38,25~43,27~47,30~52,33~58,35~61,37~63,38~65,40~69,42~72";
const ELITE_QUIET: Bindings = &[
    ((9, 8), ModelSpecific(ModelProperty::ResetCause)),
    ((9, 10), ModelSpecific(ModelProperty::Fixed(0))),
    ((9, 11), ModelSpecific(ModelProperty::RadioCountry)),
    ((9, 12), ModelSpecific(ModelProperty::Text(ELITE_AREAS))),
    ((10, 1), ModelSpecific(ModelProperty::SetUsedHours)),
    ((11, 4), ModelSpecific(ModelProperty::AirHold)),
    ((12, 1), ModelSpecific(ModelProperty::TagUidText)),
    ((12, 3), ModelSpecific(ModelProperty::TagProduct)),
];
const PRO_QUIET: Bindings = &[
    FOUR_QUIET[0],
    FOUR_QUIET[2],
    FOUR_QUIET[3],
    FOUR_QUIET[4],
    FOUR_QUIET[5],
    FOUR_QUIET[6],
    FOUR_QUIET[7],
    FOUR_QUIET[8],
    FOUR_QUIET[9],
    FOUR_QUIET[10],
    ((9, 11), ModelSpecific(ModelProperty::Fixed(-1))),
    ((9, 12), ModelSpecific(ModelProperty::Areas)),
];

const fn controls(speeds: &SpeedProfile, direct_rpm: bool) -> Controls {
    use purifier_core::{FAN_LEVEL_MAX, FAN_LEVEL_MIN, FAVORITE_RPM};
    Controls {
        manual_levels: if speeds.manual_rpm.is_some() {
            Some((FAN_LEVEL_MIN, FAN_LEVEL_MAX))
        } else {
            None
        },
        // The controller validates at most fifteen levels from this static table.
        favorite_level_max: speeds.favorite_rpm.len().saturating_sub(1) as u8,
        favorite_rpm: if direct_rpm {
            Some((*FAVORITE_RPM.start(), *FAVORITE_RPM.end()))
        } else {
            None
        },
        brightness_max: speeds.brightness_max,
    }
}

// Protocol with power at 2:1, mode at 2:4 and particles at 3:4.
const fn mapped(
    model: &'static str,
    startup: miio_device::profile::Startup,
    extra: Bindings,
    controls: Controls,
) -> Profile {
    Profile {
        model,
        startup,
        dialect: Dialect::Mapped,
        fault_encoding: FaultEncoding::Sensor,
        factory_poll_ms: 140,
        command_slot_ms: 100,
        active_poll_ms: None,
        properties: (PM25_AT_3_4, extra),
        unreported: &[],
        controls,
        rpm_limit: u16::MAX,
        inverted_brightness: false,
        pm_limit: 1000,
        hours_limit: 65000,
        filter_days_limit: None,
        h44_min: 0,
        h44_max: 1000,
        radio_info: RadioInfo::Mac,
        reporting: ReportStyle::Filter,
        notifications: Notifications::Always,
        door_opened_event: Some((9, 3)),
        grille_opened_event: Some((9, 4)),
        locked_key_event: (9, 2),
        filter_spent_event: (9, 5),
        motor_stalled_event: Some((9, 1)),
        actions: [Some((2, 1)), Some((9, 1)), Some((9, 2)), Some((4, 1))],
        takes_update_words: true,
    }
}
/// Xiaomi Elite.
pub static MEB1: Product = Product {
    model: crate::Model::Meb1,
    motor: crate::motor::MEB1,
    treatment: Treatment {
        plasma: true,
        uv: true,
        ..Treatment::NONE
    },
    wire: Profile {
        unreported: ELITE_QUIET,
        h44_min: 1,
        h44_max: 600,
        radio_info: RadioInfo::MacAndCountry,
        reporting: ReportStyle::ParticleBand,
        notifications: Notifications::CloudOffFirst,
        door_opened_event: Some((9, 4)),
        grille_opened_event: None,
        actions: [Some((2, 1)), Some((9, 1)), Some((9, 2)), None],
        factory_poll_ms: 200,
        // After power-on, nominal interval from quiet stock simulator runs.
        active_poll_ms: Some(216),
        ..mapped(
            "zhimi.airp.meb1",
            VersionFirst {
                echo_off: true,
                ble: Some(7979),
            },
            ELITE,
            controls(&super::MEB1, false),
        )
    },
    speeds: &super::MEB1,
};
/// Xiaomi 4.
pub static MB5: Product = Product {
    model: crate::Model::Mb5,
    motor: crate::motor::MB5,
    treatment: Treatment {
        ionizer: true,
        ..Treatment::NONE
    },
    wire: Profile {
        fault_encoding: FaultEncoding::SensorAndFilter,
        unreported: FOUR_QUIET,
        filter_days_limit: Some(crate::FILTER_HOURS_MB5_VB4 / 24),
        command_slot_ms: 0,
        ..mapped(
            "zhimi.airp.mb5",
            VersionFirst {
                echo_off: false,
                ble: Some(5318),
            },
            FOUR,
            controls(&super::MB5, true),
        )
    },
    speeds: &super::MB5,
};
/// Xiaomi 4 Pro. Both favorite indices address the same controller field.
pub static VB4: Product = Product {
    model: crate::Model::Vb4,
    motor: crate::motor::VB4,
    treatment: Treatment {
        ionizer: true,
        ..Treatment::NONE
    },
    wire: Profile {
        fault_encoding: FaultEncoding::SensorAndFilter,
        unreported: PRO_QUIET,
        filter_days_limit: Some(crate::FILTER_HOURS_MB5_VB4 / 24),
        reporting: ReportStyle::FilterDetails,
        ..mapped(
            "zhimi.airp.vb4",
            VersionFirst {
                echo_off: false,
                ble: Some(4589),
            },
            PRO,
            controls(&super::VB4, true),
        )
    },
    speeds: &super::VB4,
};
/// Smartmi. This product exposes neither Manual nor a preset level.
pub static ZA1: Product = Product {
    model: crate::Model::Za1,
    motor: crate::motor::ZA1,
    treatment: Treatment::NONE,
    wire: Profile {
        model: "zhimi.airpurifier.za1",
        startup: VersionFirst {
            echo_off: false,
            ble: Some(1167),
        },
        dialect: Dialect::Mapped,
        fault_encoding: FaultEncoding::Priority,
        radio_info: RadioInfo::Country,
        factory_poll_ms: 400,
        command_slot_ms: 100,
        active_poll_ms: None,
        reporting: ReportStyle::Gas,
        notifications: Notifications::Cloud,
        controls: controls(&super::ZA1, false),
        properties: (
            &[
                ((2, 1), Power),
                ((2, 2), Fault),
                ((2, 5), Mode),
                ((3, 6), Pm25),
                ((3, 7), Humidity),
                ((3, 8), Temperature),
                ((4, 3), FilterLife),
                ((4, 5), FilterHours),
                ((5, 1), Buzzer),
                ((6, 1), Brightness),
                ((7, 1), ChildLock),
                ((10, 10), Favorite),
                ((10, 11), MotorRpm),
                ((3, 1), ModelSpecific(ModelProperty::Gas)),
                ((15, 13), ModelSpecific(ModelProperty::Gestures)),
                ((16, 1), ModelSpecific(ModelProperty::Units)),
            ],
            &[],
        ),
        unreported: &[
            ((9, 1), ModelSpecific(ModelProperty::FilterHoursMax(3500))),
            ((9, 2), ModelSpecific(ModelProperty::UsedHours)),
            ((12, 1), ModelSpecific(ModelProperty::RunningSeconds)),
            ((13, 1), ModelSpecific(ModelProperty::Volume)),
            ((13, 2), ModelSpecific(ModelProperty::MeanPm25)),
            (
                (13, 4),
                ModelSpecific(ModelProperty::Text("20,35,40,55,150")),
            ),
            ((13, 5), ModelSpecific(ModelProperty::Fixed(1))),
            ((13, 7), ModelSpecific(ModelProperty::Fixed(1))),
            ((13, 8), ModelSpecific(ModelProperty::PmBand)),
            ((14, 1), ModelSpecific(ModelProperty::TagUid)),
            ((14, 2), ModelSpecific(ModelProperty::TagPageBack(0))),
            ((14, 3), ModelSpecific(ModelProperty::TagPageBack(1))),
            ((14, 4), ModelSpecific(ModelProperty::TagPageBack(2))),
            ((14, 5), ModelSpecific(ModelProperty::TagPageBack(3))),
            ((15, 6), ModelSpecific(ModelProperty::ResetCause)),
            ((15, 8), ModelSpecific(ModelProperty::Fixed(0))),
            ((15, 9), ModelSpecific(ModelProperty::Fixed(0))),
        ],
        rpm_limit: 3000,
        inverted_brightness: true,
        pm_limit: 600,
        h44_min: 1,
        h44_max: 600,
        hours_limit: 15000,
        filter_days_limit: None,
        door_opened_event: Some((9, 2)),
        grille_opened_event: None,
        filter_spent_event: (9, 1),
        locked_key_event: (8, 1),
        motor_stalled_event: None,
        actions: [None; 4],
        takes_update_words: true,
    },
    speeds: &super::ZA1,
};
