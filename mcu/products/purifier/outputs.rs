//! Acoustic rendering, lamp calibration and sensor power schedule.
use crate::{BufferedModel, tone::SoundSet};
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
    /// Two PWM channels. Duty percentages by air band, first dim then bright.
    TwoChannelMix(&'static [[[u8; 2]; 6]; 2]),
    /// Three PWM channels. Duty percentages by air band, first dim then bright.
    ThreeChannelMix(&'static [[[u8; 3]; 6]; 2]),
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
    /// Follow application power, allowing the sensor to run on after shutdown.
    WithPower {
        /// Initial run and post-shutdown hold in milliseconds.
        after_stop_ms: u16,
    },
}

/// Outputs driven by the common application.
#[derive(Clone, Copy)]
pub struct OutputProfile {
    /// Sound generator and note sequences.
    pub sounds: SoundSet,
    /// Lamp topology and intensities.
    pub indicators: Option<Indicators>,
    /// Particle sensor power schedule.
    pub sensor: SensorSchedule,
}

impl OutputProfile {
    /// A fixed acknowledgement tone, no lamp channels and continuous
    /// acquisition. The board may also expose a separate display bus.
    pub const CHIRP_ONLY: Self = Self {
        sounds: SoundSet::Chirp,
        indicators: None,
        sensor: SensorSchedule::Continuous,
    };
}

/// Runtime choices resolved without inspecting peripheral or scheduling type.
pub const fn outputs(model: BufferedModel) -> OutputProfile {
    model.outputs()
}

#[cfg(any(mb5, vb4))]
/// Duty in percent of green and red on 4 and 4 Pro by air band, dim and bright.
pub(crate) const TWO_CHANNEL_DUTY: [[[u8; 2]; 6]; 2] = [
    [[3, 0], [2, 3], [1, 4], [0, 3], [0, 3], [0, 3]],
    [[4, 0], [6, 9], [1, 9], [0, 7], [0, 7], [0, 7]],
];
