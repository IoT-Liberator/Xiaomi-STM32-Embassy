//! Host-testable MIIO bindings for the shared controls. A board supplies its own
//! hardware-specific capabilities and storage. No automatic OTA commands are issued.
use miio_device::profile::{
    Bindings,
    Field::{
        Brightness, Buzzer, ChildLock, Door, Fault, Favorite, FilterHours, FilterLife, Humidity,
        Mode, MotorRpm, Pm25, Power, Preset, TargetRpm, Temperature,
    },
    Profile,
    Properties::Mapped,
    Startup::VersionFirst,
};
#[cfg(feature = "product-io")]
use miio_device::profile::{Extra, Field::Product as Aux};
use purifier_core::profile::SpeedProfile;

/// Wire and controller data selected as one unit.
pub struct Product {
    /// Stock UART dialect.
    pub wire: Profile,
    /// Nominal controller speeds.
    pub speeds: &'static SpeedProfile,
}

const MODERN: Bindings = &[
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
    #[cfg(feature = "product-io")]
    ((2, 5), Aux(Extra::SpeedBand)),
    #[cfg(not(feature = "product-io"))]
    ((2, 5), Preset),
    ((9, 4), TargetRpm),
    #[cfg(feature = "product-io")]
    ((9, 5), Aux(Extra::FavoriteLevel)),
    #[cfg(not(feature = "product-io"))]
    ((9, 5), Favorite),
    ((9, 6), Door),
    #[cfg(feature = "product-io")]
    ((9, 9), Aux(Extra::ManualLevel)),
    #[cfg(not(feature = "product-io"))]
    ((9, 9), Preset),
    #[cfg(feature = "product-io")]
    ((2, 6), Aux(Extra::Ionizer)),
    #[cfg(feature = "product-io")]
    ((14, 1), Aux(Extra::Units)),
    #[cfg(feature = "product-io")]
    ((4, 4), Aux(Extra::FilterDays)),
    #[cfg(feature = "product-io")]
    ((9, 2), Aux(Extra::FavoriteRpm)),
    #[cfg(feature = "product-io")]
    ((12, 1), Aux(Extra::TagUid)),
];
const PRO: Bindings = &[
    FOUR[0],
    FOUR[1],
    FOUR[2],
    FOUR[3],
    FOUR[4],
    #[cfg(feature = "product-io")]
    ((15, 1), Aux(Extra::FavoriteLevel)),
    #[cfg(not(feature = "product-io"))]
    ((15, 1), Favorite),
    #[cfg(feature = "product-io")]
    ((2, 6), Aux(Extra::Ionizer)),
    #[cfg(feature = "product-io")]
    ((14, 1), Aux(Extra::Units)),
    #[cfg(feature = "product-io")]
    ((3, 8), Aux(Extra::Index)),
    #[cfg(feature = "product-io")]
    ((3, 9), Aux(Extra::Band)),
    #[cfg(feature = "product-io")]
    ((4, 4), Aux(Extra::FilterDays)),
    #[cfg(feature = "product-io")]
    ((9, 2), Aux(Extra::FavoriteRpm)),
    #[cfg(feature = "product-io")]
    ((12, 1), Aux(Extra::TagUid)),
    #[cfg(feature = "product-io")]
    ((12, 3), Aux(Extra::TagProduct)),
];
const ELITE: Bindings = &[
    ((2, 5), Preset),
    ((14, 1), Favorite),
    #[cfg(feature = "product-io")]
    ((3, 8), Aux(Extra::Index)),
    #[cfg(feature = "product-io")]
    ((3, 9), Aux(Extra::Band)),
    #[cfg(feature = "product-io")]
    ((2, 6), Aux(Extra::Plasma)),
    #[cfg(feature = "product-io")]
    ((2, 7), Aux(Extra::Uv)),
    #[cfg(feature = "product-io")]
    ((15, 1), Aux(Extra::Units)),
];

/// Read but never reported. On 4, tag page 5 is hex as well.
#[cfg(feature = "product-io")]
const FOUR_QUIET: Bindings = &[
    ((12, 2), Aux(Extra::TagPage(0))),
    ((12, 3), Aux(Extra::TagPage(1))),
    ((12, 4), Aux(Extra::TagPage(2))),
    ((12, 5), Aux(Extra::TagPage(3))),
    ((9, 8), Aux(Extra::ResetCause)),
    ((9, 10), Aux(Extra::Country)),
    ((11, 3), Aux(Extra::PmBand)),
    ((11, 4), Aux(Extra::AirHold)),
];
#[cfg(feature = "product-io")]
const PRO_QUIET: Bindings = &[
    FOUR_QUIET[0],
    FOUR_QUIET[2],
    FOUR_QUIET[3],
    FOUR_QUIET[4],
    FOUR_QUIET[5],
    FOUR_QUIET[6],
    FOUR_QUIET[7],
    ((9, 12), Aux(Extra::Areas)),
];
#[cfg(not(feature = "product-io"))]
const FOUR_QUIET: Bindings = &[];
#[cfg(not(feature = "product-io"))]
const PRO_QUIET: Bindings = &[];

const fn modern(model: &'static str, ble: u16, extra: Bindings, elite: bool) -> Profile {
    Profile {
        model,
        startup: VersionFirst {
            echo_off: elite,
            ble: Some(ble),
        },
        properties: Mapped(MODERN, extra),
        quiet: &[],
        rpm_limit: u16::MAX,
        inverted_brightness: false,
        pm_limit: 1000,
        hours_limit: 65000,
        door: if elite { None } else { Some((9, 3)) },
        #[cfg(feature = "product-io")]
        grille: if elite { None } else { Some((9, 4)) },
        locked: (9, 2),
        spent: (9, 5),
        stalled: Some((9, 1)),
        actions: [Some((2, 1)), Some((9, 1)), Some((9, 2))],
        update_words: false,
    }
}
/// Xiaomi Elite.
pub static MEB1: Product = Product {
    wire: modern("zhimi.airp.meb1", 7979, ELITE, true),
    speeds: &super::MEB1,
};
/// Xiaomi 4.
pub static MB5: Product = Product {
    wire: Profile {
        quiet: FOUR_QUIET,
        ..modern("zhimi.airp.mb5", 5318, FOUR, false)
    },
    speeds: &super::MB5,
};
/// Xiaomi 4 Pro. Both favorite indices address the same controller field.
pub static VB4: Product = Product {
    wire: Profile {
        update_words: true,
        quiet: PRO_QUIET,
        ..modern("zhimi.airp.vb4", 4589, PRO, false)
    },
    speeds: &super::VB4,
};
/// Smartmi. This product exposes neither Manual nor a preset level.
pub static ZA1: Product = Product {
    wire: Profile {
        model: "zhimi.airpurifier.za1",
        startup: VersionFirst {
            echo_off: false,
            ble: None,
        },
        properties: Mapped(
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
                ((10, 11), MotorRpm),
                #[cfg(feature = "product-io")]
                ((3, 1), Aux(Extra::Gas)),
                #[cfg(feature = "product-io")]
                ((15, 13), Aux(Extra::Gestures)),
                #[cfg(feature = "product-io")]
                ((16, 1), Aux(Extra::Units)),
            ],
            &[],
        ),
        quiet: &[((10, 10), Favorite)],
        rpm_limit: 3000,
        inverted_brightness: true,
        pm_limit: 600,
        hours_limit: 15000,
        door: Some((9, 2)),
        #[cfg(feature = "product-io")]
        grille: None,
        spent: (9, 1),
        locked: (8, 1),
        stalled: None,
        actions: [None; 3],
        update_words: false,
    },
    speeds: &super::ZA1,
};
