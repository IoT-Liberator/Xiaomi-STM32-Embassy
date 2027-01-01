//! Panel colors, acoustic rendering, filter rating and sensor schedule.
use crate::outputs::*;
use crate::tone::SoundSet;
use SensorSchedule::*;
use purifier_core::filter::Lifetime;
pub(crate) const OUTPUTS: OutputProfile = OutputProfile {
    sounds: SoundSet::Chirp,
    filter: Lifetime::floor_remaining(3500),
    indicators: Indicators {
        air: AirLamps::OneOfThree { dim: 3, bright: 10 },
        keys: Option::None,
    },
    sensor: Continuous,
};
