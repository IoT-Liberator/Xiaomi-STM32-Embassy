//! Product data: speed tables below, electrical parameters in `motor.rs`,
//! buzzer patterns in `tone.rs` and MIIO bindings in `wire.rs`. For the steps
//! to add a model see Model in `purifier-models/src/lib.rs`.
//! The speeds are those of the original firmware of each model.
#![no_std]
#![forbid(unsafe_code)]
pub mod motor;
pub mod segmented;
pub mod tone;
pub mod whole_hz;
pub use purifier_models::{Hardware, Model};

use purifier_core::profile::SpeedProfile;

/// Favorite speeds of the 3H. whole_hz.rs derives the timer values from these RPMs.
pub const MB3_FAVORITE_RPM: [u32; 15] = [
    390, 660, 770, 1200, 1250, 1300, 1360, 1410, 1510, 1560, 1600, 1700, 1900, 1980, 2150,
];
/// Clean air of the 3H in m³/h at these speeds.
pub const MB3_CADR: [u32; 15] = [
    36, 49, 108, 185, 204, 209, 230, 251, 268, 282, 288, 319, 336, 376, 405,
];

/// Factory settings of the 3H. The unit's EEPROM can replace these at boot.
/// Auto also has an intermediate 660 rpm step below the first anchor.
pub static MB3: SpeedProfile = SpeedProfile {
    brightness_max: purifier_core::BRIGHTNESS_MAX,
    favorite_rpm: &MB3_FAVORITE_RPM,
    cadr: Some(&MB3_CADR),
    manual_rpm: Some([770, 1600, 1900]),
    sleep_rpm: 390,
    auto_rpm: [390, 770, 1300, 1600, 1900, 2150],
    auto_low_rpm: Some(660),
    pm25_limits: [35, 75, 115, 150, 250],
    coarse_limits: None,
    top_from: 251,
    margin: 7,
    interval_ms: 10_000,
    hold_ms: 0,
};

const STANDARD_PM: [u16; 5] = [20, 35, 55, 100, 150];
const COARSE: Option<[u16; 5]> = Some([8, 16, 24, 32, 41]);

/// Elite (meb1), original firmware 0057.
pub static MEB1: SpeedProfile = SpeedProfile {
    brightness_max: purifier_core::BRIGHTNESS_MAX,
    favorite_rpm: &[
        470, 600, 700, 800, 900, 1000, 1100, 1200, 1300, 1400, 1500, 1550, 1600, 1650, 1700,
    ],
    cadr: None,
    manual_rpm: Some([900, 1150, 1400]),
    sleep_rpm: 470,
    auto_rpm: [470, 900, 1150, 1250, 1400, 1700],
    auto_low_rpm: None,
    pm25_limits: STANDARD_PM,
    coarse_limits: COARSE,
    top_from: 151,
    margin: 0,
    interval_ms: 0,
    hold_ms: 5001,
};

/// Xiaomi 4 (mb5), original firmware 0023.
pub static MB5: SpeedProfile = SpeedProfile {
    brightness_max: purifier_core::BRIGHTNESS_MAX,
    favorite_rpm: &[
        450, 520, 900, 1050, 1250, 1400, 1450, 1500, 1640, 1700, 1800, 2000,
    ],
    cadr: Some(&[56, 82, 102, 153, 197, 236, 247, 280, 306, 316, 355, 400]),
    manual_rpm: Some([900, 1250, 1500]),
    sleep_rpm: 450,
    auto_rpm: [450, 900, 1050, 1250, 1500, 2000],
    auto_low_rpm: None,
    pm25_limits: STANDARD_PM,
    coarse_limits: None,
    top_from: 150,
    margin: 7,
    interval_ms: 10_000,
    hold_ms: 0,
};

/// Xiaomi 4 Pro (vb4), original firmware 0027.
pub static VB4: SpeedProfile = SpeedProfile {
    brightness_max: purifier_core::BRIGHTNESS_MAX,
    favorite_rpm: &[
        490, 600, 860, 900, 1050, 1200, 1280, 1360, 1440, 1520, 1580, 1650,
    ],
    cadr: Some(&[143, 184, 260, 281, 322, 367, 394, 414, 438, 455, 475, 500]),
    manual_rpm: Some([860, 1050, 1360]),
    sleep_rpm: 490,
    auto_rpm: [490, 860, 900, 1050, 1360, 1650],
    auto_low_rpm: None,
    pm25_limits: STANDARD_PM,
    coarse_limits: COARSE,
    top_from: 150,
    margin: 0,
    interval_ms: 2000,
    hold_ms: 0,
};

/// Smartmi (za1), original firmware 0021. It has no Manual mode.
pub static ZA1: SpeedProfile = SpeedProfile {
    brightness_max: purifier_core::BRIGHTNESS_MAX,
    favorite_rpm: &[
        420, 640, 850, 960, 1030, 1250, 1360, 1410, 1510, 1560, 1660, 1700, 1850, 1980, 2150,
    ],
    // The original counts 25 m³/h at every speed.
    cadr: Some(&[25; 15]),
    manual_rpm: None,
    sleep_rpm: 420,
    auto_rpm: [420, 640, 1250, 1410, 1700, 2150],
    auto_low_rpm: None,
    pm25_limits: [20, 35, 40, 55, 150],
    coarse_limits: None,
    top_from: 151,
    margin: 0,
    interval_ms: 1500,
    hold_ms: 0,
};
// The segment panels expose whole clock Hz. Express them in the controller's
// nominal RPM units for demand, without inferring actual rotor speed.
const fn nominal_rpm(hz: u16) -> u16 {
    hz * purifier_core::profile::Rpm::RPM_PER_HZ
}

const fn nominal_speeds<const N: usize>(hz: [u16; N]) -> [u16; N] {
    let mut rpm = hz;
    let mut i = 0;
    while i < N {
        rpm[i] = nominal_rpm(hz[i]);
        i += 1;
    }
    rpm
}

/// Both 3C revisions use direct Favorite RPM with a reset value of 2000.
/// Settled sweeps show no hysteresis. Response timing still needs a bench.
pub static MB4: SpeedProfile = SpeedProfile {
    brightness_max: 8,
    favorite_rpm: &[2000],
    cadr: None,
    manual_rpm: None,
    sleep_rpm: nominal_rpm(97),
    auto_rpm: nominal_speeds([97, 212, 312, 400, 425, 500]),
    auto_low_rpm: None,
    pm25_limits: [35, 74, 115, 149, 249],
    coarse_limits: None,
    top_from: 250,
    margin: 0,
    interval_ms: 0,
    hold_ms: 0,
};

/// 4 Lite offers fifteen indexed Favorite settings, from 105 to 474 Hz.
pub static RMB1: SpeedProfile = SpeedProfile {
    brightness_max: purifier_core::BRIGHTNESS_MAX,
    favorite_rpm: &[
        420, 520, 620, 720, 820, 920, 1016, 1116, 1220, 1316, 1420, 1516, 1620, 1792, 1896,
    ],
    sleep_rpm: nominal_rpm(105),
    auto_rpm: nominal_speeds([105, 130, 230, 279, 379, 474]),
    pm25_limits: STANDARD_PM,
    top_from: 151,
    ..MB4
};

pub mod wire;
