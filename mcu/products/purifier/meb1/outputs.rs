//! Panel colors, acoustic rendering, filter rating and sensor schedule.
use crate::outputs::*;
use crate::tone::SoundSet;
use SensorSchedule::*;
use purifier_core::filter::Lifetime;
/// PWM duty percentages for dim and bright by air band.
const THREE_CHANNEL_DUTY: [[[u8; 3]; 6]; 2] = [
    [
        [0, 0, 14],
        [20, 10, 8],
        [20, 3, 1],
        [0, 20, 0],
        [0, 20, 0],
        [0, 20, 0],
    ],
    [
        [0, 0, 70],
        [100, 50, 40],
        [100, 15, 5],
        [0, 100, 0],
        [0, 100, 0],
        [0, 100, 0],
    ],
];

pub(crate) const OUTPUTS: OutputProfile = OutputProfile {
    sounds: SoundSet::StruckChime,
    filter: Lifetime::floor_used(8200),
    indicators: Indicators {
        air: AirLamps::ThreeChannelMix(&THREE_CHANNEL_DUTY),
        keys: Some(KeyLamps {
            standby: [0, 10],
            dark: [10, 10],
            dim: [10, 10],
            bright: [100, 100],
        }),
    },
    sensor: WithPower { after_stop_ms: 0 },
};
