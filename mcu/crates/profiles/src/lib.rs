//! Product data: speed tables below, electrical parameters in `motor.rs`,
//! buzzer patterns in `tone.rs` and MIIO bindings in `wire.rs`. For the steps
//! to add a model see Model in `slot-image/src/product.rs`.
//! The speeds are those of the original firmware of each model.
#![no_std]
#![forbid(unsafe_code)]
pub mod motor;
pub mod tone;
pub mod whole_hz;
pub use slot_image::{Hardware, Model};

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

/// Elite 0057 meb1 table at 0x2000318c.
pub static MEB1: SpeedProfile = SpeedProfile {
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

/// Xiaomi 4 0023, RAM 0x200006fc and 0x2000072c.
pub static MB5: SpeedProfile = SpeedProfile {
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

/// Xiaomi 4 Pro 0027, RAM 0x2000022c and 0x2000025c.
pub static VB4: SpeedProfile = SpeedProfile {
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
    interval_ms: 0,
    hold_ms: 0,
};

/// Smartmi 0021, RAM 0x20000004. No Manual branch in the observed dispatcher.
pub static ZA1: SpeedProfile = SpeedProfile {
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
    interval_ms: 0,
    hold_ms: 0,
};
pub mod wire;
