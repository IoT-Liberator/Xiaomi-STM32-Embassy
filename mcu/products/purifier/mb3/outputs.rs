//! Audible feedback, interlock behavior, wear and indication for this product.
use crate::outputs::*;
use crate::tone::SoundSet;
use SensorSchedule::*;
use purifier_core::filter::Lifetime;
pub(crate) const OUTPUTS: OutputProfile = OutputProfile {
    sounds: SoundSet::Chirp,
    feedback: FeedbackPolicy {
        settings: false,
        contacts: false,
        startup: false,
        muted_lock: false,
        update: false,
    },
    filter: Lifetime::floor_remaining(3500),
    switched_rail: false,
    minimum_start_ms: 0,
    refuse_open: false,
    preserve_power: false,
    indicators: Indicators {
        air: AirLamps::OneOfThree { dim: 3, bright: 10 },
        keys: Option::None,
    },
    sensor: Continuous,
};
