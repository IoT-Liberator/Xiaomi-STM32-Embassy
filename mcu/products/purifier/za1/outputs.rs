//! Audible feedback, interlock behavior, wear and indication for this product.
use crate::outputs::*;
use crate::tone::SoundSet;
use SensorSchedule::*;
use purifier_core::filter::Lifetime;
pub(crate) const OUTPUTS: OutputProfile = OutputProfile {
    sounds: SoundSet::LowPiezo,
    feedback: FeedbackPolicy {
        settings: false,
        contacts: true,
        startup: true,
        muted_lock: false,
        update: false,
    },
    filter: Lifetime::floor_remaining(3500),
    switched_rail: false,
    minimum_start_ms: 0,
    refuse_open: false,
    preserve_power: false,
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
    sensor: WithPower { lag_ms: 2000 },
};
