//! Panel colors, acoustic rendering, filter rating and sensor schedule.
use crate::outputs::*;
use crate::tone::SoundSet;
use purifier_core::filter::Lifetime;

pub(crate) const OUTPUTS: OutputProfile = OutputProfile {
    sounds: SoundSet::HighPiezo,
    filter: Lifetime::floor_used(crate::FILTER_HOURS_MB5_VB4),
    indicators: Indicators {
        air: AirLamps::TwoChannelMix(&TWO_CHANNEL_DUTY),
        keys: None,
    },
    sensor: SensorSchedule::Periodic { initial_ms: 4500 },
};
