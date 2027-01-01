//! Panel colors, acoustic rendering and sensor schedule.
use crate::outputs::*;
use crate::tone::SoundSet;

pub(crate) const OUTPUTS: OutputProfile = OutputProfile {
    sounds: SoundSet::HighPiezo,
    indicators: Some(Indicators {
        air: AirLamps::TwoChannelMix(&TWO_CHANNEL_DUTY),
        keys: None,
    }),
    sensor: SensorSchedule::Periodic { initial_ms: 4500 },
};
