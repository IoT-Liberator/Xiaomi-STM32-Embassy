//! A preset is one percentage inside the range represented by its gear.
//! These are protocol settings. A physical RPM calibration is unknown.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Gear {
    pub upper_percent: u8,
    pub preset_percent: u8,
}

/// The three observed products use the same four gears in both wind modes.
pub(crate) const GEARS: &[Gear] = &[
    Gear {
        upper_percent: 27,
        preset_percent: 1,
    },
    Gear {
        upper_percent: 54,
        preset_percent: 35,
    },
    Gear {
        upper_percent: 80,
        preset_percent: 74,
    },
    Gear {
        upper_percent: 100,
        preset_percent: 100,
    },
];
