//! Smartmi standing fan settings and protocol state for host simulation.
//!
//! A demand describes the user's request. The application cannot energize a
//! motor, select a pin mode, or enter a bootloader.
#![no_std]
#![forbid(unsafe_code)]

mod properties;
mod wind;

use fan_boards::BoardProfile;
use smartmi_link::{Dialect, Model};
use wind::Wind;
pub use wind::{Mode, Speed};

/// The application request for oscillation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Oscillation {
    /// Oscillation disabled.
    Off,
    /// Oscillation enabled at the current angle, including the initial setting.
    Enabled {
        /// Requested sweep angle in degrees.
        angle_degrees: Option<u8>,
    },
}

/// Requested fan behavior for simulation. It has no hardware output path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Demand {
    /// The fan is off.
    Off,
    /// The fan is on.
    On {
        /// Wind mode.
        mode: Mode,
        /// Discrete gear or a stepless percentage.
        speed: Speed,
        /// Oscillation request.
        oscillation: Oscillation,
    },
}

/// An observed ZA5 climate reading provided by a sensor adapter or simulation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Climate {
    temperature_tenths_c: i16,
    humidity_percent: u8,
}

impl Climate {
    /// Construct a reading inside the model's reporting range.
    pub fn new(temperature_tenths_c: i16, humidity_percent: u8) -> Option<Self> {
        ((-300..=1000).contains(&temperature_tenths_c) && humidity_percent <= 100).then_some(Self {
            temperature_tenths_c,
            humidity_percent,
        })
    }
}

/// A host-testable application instance for one evidence-backed board profile.
#[derive(Clone)]
pub struct Fan {
    board: &'static BoardProfile,
    on: bool,
    wind: Wind,
    oscillating: bool,
    angle: u8,
    // These are protocol settings only. They are not wired to I/O.
    child_lock: bool,
    // Legacy accepts levels 0..=2. Numeric MIoT uses false/true.
    buzzer: u8,
    brightness: u8,
    remaining_ms: u64,
    climate: Option<Climate>,
}

impl Fan {
    /// Start off using the simulated erased-EEPROM settings. No persistence is modeled.
    pub const fn new(board: &'static BoardProfile) -> Self {
        let legacy = matches!(board.model().dialect(), Dialect::Legacy);
        Self {
            board,
            on: false,
            wind: Wind::new(if legacy { None } else { Some(Speed::Gear(1)) }),
            oscillating: false,
            angle: 120,
            child_lock: false,
            buzzer: if legacy { 2 } else { 1 },
            brightness: if legacy { 0 } else { 100 },
            remaining_ms: 0,
            climate: None,
        }
    }

    /// The exact model for selecting the matching UART protocol.
    pub const fn model(&self) -> Model {
        self.board.model()
    }

    /// The current request for the purposes of application simulation.
    pub const fn demand(&self) -> Demand {
        if self.on {
            Demand::On {
                mode: self.wind.mode,
                speed: self.wind.active_speed(),
                oscillation: if self.oscillating {
                    Oscillation::Enabled {
                        angle_degrees: Some(self.angle),
                    }
                } else {
                    Oscillation::Off
                },
            }
        } else {
            Demand::Off
        }
    }

    /// Supply or clear a ZA5 reading. Legacy models do not expose these readings.
    pub fn observe_climate(&mut self, reading: Option<Climate>) {
        if self.model() == Model::Za5 {
            self.climate = reading;
        }
    }

    /// Advance the simulated off-delay clock by elapsed whole seconds.
    pub fn advance(&mut self, elapsed_seconds: u32) {
        self.elapse(u64::from(elapsed_seconds) * 1000);
    }

    /// Count from the instant a delay was set, even between whole-second ticks.
    pub fn elapse(&mut self, elapsed_ms: u64) {
        if self.remaining_ms != 0 {
            self.remaining_ms = self.remaining_ms.saturating_sub(elapsed_ms);
            if self.remaining_ms == 0 {
                self.set_power(false);
            }
        }
    }

    fn select_speed(&mut self, speed: Speed) {
        self.wind.select(speed);
        self.on = true;
    }

    fn set_power(&mut self, on: bool) {
        if on {
            // First power-on selects gear 1. Later cycles resume the last speed.
            self.select_speed(self.wind.active_speed());
        } else {
            self.on = false;
            self.remaining_ms = 0;
        }
    }
}
