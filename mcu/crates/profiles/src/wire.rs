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
    ((2, 5), Preset),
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
    ((9, 4), TargetRpm),
    ((9, 5), Favorite),
    ((9, 6), Door),
    ((9, 9), Preset),
    #[cfg(feature = "product-io")]
    ((2, 6), Aux(Extra::Ionizer)),
    #[cfg(feature = "product-io")]
    ((14, 1), Aux(Extra::Units)),
    #[cfg(feature = "product-io")]
    ((4, 4), Aux(Extra::FilterDays)),
];
const PRO: Bindings = &[
    FOUR[0],
    FOUR[1],
    FOUR[2],
    FOUR[3],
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
];
const ELITE: Bindings = &[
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
    wire: modern("zhimi.airp.mb5", 5318, FOUR, false),
    speeds: &super::MB5,
};
/// Xiaomi 4 Pro. Both favorite indices address the same controller field.
pub static VB4: Product = Product {
    wire: Profile {
        update_words: true,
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
