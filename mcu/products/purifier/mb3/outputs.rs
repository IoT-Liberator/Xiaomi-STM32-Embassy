//! Panel colors, acoustic rendering and sensor schedule.
use crate::outputs::*;
use crate::tone::SoundSet;
use SensorSchedule::*;
pub(crate) const OUTPUTS: OutputProfile = OutputProfile {
    sounds: SoundSet::Chirp,
    indicators: Some(Indicators {
        air: AirLamps::OneOfThree { dim: 3, bright: 10 },
        keys: Option::None,
    }),
    sensor: Continuous,
};
