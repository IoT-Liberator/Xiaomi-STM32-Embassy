//! Output capabilities and event choices of the fitted panel, power rails and filter.
use crate::{Model, tone::SoundSet};
use purifier_core::filter::Lifetime;
/// Audible panel events are independent of pitch, strike and decay.
/// Identify is requested directly in runtime/control.rs and obeys update hold.
#[derive(Clone, Copy)]
pub struct FeedbackPolicy {
    /// Acknowledge changes to settings.
    pub settings: bool,
    /// Announce a contact opening.
    pub contacts: bool,
    /// Play the startup cue.
    pub startup: bool,
    /// A lock acknowledgement is audible even when muted.
    pub muted_lock: bool,
    /// Play the firmware update cue.
    pub update: bool,
}

#[derive(Clone, Copy)]
/// Air quality and key lamp outputs.
pub struct Indicators {
    /// Air quality lamp driver.
    pub air: AirLamps,
    /// Levels for fitted key lighting.
    pub keys: Option<KeyLamps>,
}

#[derive(Clone, Copy)]
/// Physical channel mix and percentages.
pub enum AirLamps {
    /// Choose a single color with two brightness levels.
    OneOfThree {
        /// Dim duty in percent.
        dim: u8,
        /// Bright duty in percent.
        bright: u8,
    },
    /// Mix two PWM channels.
    TwoChannelMix,
    /// Mix three PWM channels.
    ThreeChannelMix,
}

/// Key PWM percentages in pin order, independent of the air lamps.
#[derive(Clone, Copy)]
pub struct KeyLamps {
    /// Standby brightness.
    pub standby: [u8; 2],
    /// Keys when the display is off.
    pub dark: [u8; 2],
    /// Low display level.
    pub dim: [u8; 2],
    /// Full display level.
    pub bright: [u8; 2],
}

#[derive(Clone, Copy)]
/// Acquisition duty cycle.
pub enum SensorSchedule {
    /// Powered continuously.
    Continuous,
    /// Cycle periodically after an initial run.
    Periodic {
        /// First sampling window.
        initial_ms: u16,
    },
    /// Follow application power with a startup delay.
    WithPower {
        /// Startup delay in milliseconds.
        lag_ms: u16,
    },
}

/// Outputs driven by the common application.
#[derive(Clone, Copy)]
pub struct OutputProfile {
    /// Sound generator and note sequences.
    pub sounds: SoundSet,
    /// Events that trigger feedback.
    pub feedback: FeedbackPolicy,
    /// Rated life and rounding convention.
    pub filter: Lifetime,
    /// Stop the second output rail after a grille interlock.
    pub switched_rail: bool,
    /// Minimum-speed start interval required by the drive.
    pub minimum_start_ms: u16,
    /// The factory protocol reports an explicit power refusal at an open contact.
    pub refuse_open: bool,
    /// Preserve power when accepting factory settings.
    pub preserve_power: bool,
    /// Lamp topology and intensities.
    pub indicators: Indicators,
    /// Particle sensor power schedule.
    pub sensor: SensorSchedule,
}

/// Runtime choices resolved without inspecting peripheral or scheduling type.
pub const fn outputs(model: Model) -> OutputProfile {
    model.outputs()
}

#[cfg(any(product = "mb5", product = "vb4"))]
/// Shared factory defaults for the 4 and 4 Pro. The piezo circuit is selected separately.
pub(crate) const fn four_series_defaults(sounds: SoundSet) -> OutputProfile {
    OutputProfile {
        sounds,
        feedback: FeedbackPolicy {
            settings: true,
            contacts: true,
            startup: true,
            muted_lock: true,
            update: true,
        },
        filter: Lifetime::floor_used(crate::FILTER_HOURS_MB5_VB4),
        switched_rail: true,
        minimum_start_ms: 500,
        refuse_open: true,
        preserve_power: false,
        indicators: Indicators {
            air: AirLamps::TwoChannelMix,
            keys: None,
        },
        sensor: SensorSchedule::Periodic { initial_ms: 4500 },
    }
}
