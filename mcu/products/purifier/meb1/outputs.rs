//! Audible feedback, interlock behavior, wear and indication for this product.
use crate::outputs::*;
use crate::tone::SoundSet;
use SensorSchedule::*;
use purifier_core::filter::Lifetime;
pub(crate) const OUTPUTS: OutputProfile = OutputProfile {
    sounds: SoundSet::StruckChime,
    feedback: FeedbackPolicy {
        settings: true,
        contacts: true,
        startup: true,
        muted_lock: false,
        update: true,
    },
    filter: Lifetime::floor_used(8200),
    switched_rail: false,
    minimum_start_ms: 0,
    refuse_open: false,
    preserve_power: true,
    indicators: Indicators {
        air: AirLamps::ThreeChannelMix,
        keys: Some(KeyLamps {
            standby: [0, 10],
            dark: [10, 10],
            dim: [10, 10],
            bright: [100, 100],
        }),
    },
    sensor: WithPower { lag_ms: 0 },
};
