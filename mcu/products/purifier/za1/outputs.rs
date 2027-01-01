//! Panel colors, acoustic rendering, filter rating and sensor schedule.
use crate::outputs::*;
use crate::tone::SoundSet;
use SensorSchedule::*;
use purifier_core::filter::Lifetime;
pub(crate) const OUTPUTS: OutputProfile = OutputProfile {
    sounds: SoundSet::LowPiezo,
    filter: Lifetime::floor_remaining(3500),
    indicators: Indicators {
        air: AirLamps::OneOfThree {
            dim: 15,
            bright: 30,
        },
        keys: Some(KeyLamps {
            standby: [10, 0],
            dark: [10, 0],
            dim: [50, 0],
            bright: [70, 0],
        }),
    },
    sensor: WithPower {
        after_stop_ms: 2000,
    },
};
