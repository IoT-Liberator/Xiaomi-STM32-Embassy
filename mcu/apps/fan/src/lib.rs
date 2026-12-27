//! Smartmi standing fan settings and protocol state for host simulation.
//!
//! A demand describes the user's request. The application cannot energize a
//! motor, select a pin mode, or enter a bootloader.
#![no_std]
#![forbid(unsafe_code)]

mod properties;
mod settings;
mod wind;

use fan_boards::BoardProfile;
use smartmi_link::{Dialect, Model};
use wind::Wind;
pub use wind::{Mode, Speed};

/// Decoded gestures observed in fan simulations. No pin assignment,
/// electrical polarity or hold duration is implied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelAction {
    /// Start at the retained setting or advance one preset while running.
    Speed,
    /// Toggle oscillation while running.
    Swing,
    /// Cancel the running request. Only ZA5 permits this while locked.
    Stop,
}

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
    stall_pending: bool,
}

impl Fan {
    /// Start off with the defaults observed on an erased simulated EEPROM.
    pub const fn new(board: &'static BoardProfile) -> Self {
        let legacy = matches!(board.model().dialect(), Dialect::Legacy);
        Self {
            board,
            on: false,
            wind: Wind::at_boot(Mode::Straight, Speed::Gear(1), board.model().dialect()),
            oscillating: false,
            angle: 120,
            child_lock: false,
            buzzer: if legacy { 2 } else { 1 },
            brightness: if legacy { 0 } else { 100 },
            remaining_ms: 0,
            climate: None,
            stall_pending: false,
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

    /// Handle one simulated panel event. Return the accepted settings mask
    /// for the journal, including zero for an accepted volatile action.
    pub fn panel(&mut self, action: PanelAction) -> Option<u8> {
        use properties::Setting;
        // Legacy trials identify only a lockable stop. In ZA5 simulations
        // a hold stopped a running fan even with the controls locked.
        let za5 = self.model() == Model::Za5;
        let supported = match action {
            PanelAction::Speed | PanelAction::Swing => za5 && !self.child_lock,
            PanelAction::Stop => za5 || !self.child_lock,
        };
        if !supported {
            return None;
        }
        let setting = match action {
            PanelAction::Speed if self.on => {
                self.select_speed(Speed::Gear(self.wind.gear() % 4 + 1));
                Setting::Gear
            }
            PanelAction::Speed => {
                self.set_power(true);
                Setting::Power
            }
            PanelAction::Swing if self.on => {
                self.oscillating = !self.oscillating;
                Setting::Swing
            }
            PanelAction::Stop if self.on => {
                self.set_power(false);
                Setting::Power
            }
            PanelAction::Swing | PanelAction::Stop => return None,
        };
        Some(self.settings_mask(Some(setting)))
    }

    /// Cancel a running request and queue the observed stall notification.
    /// The simulator supplies the diagnosis. No raw feedback threshold is assumed.
    pub fn report_stall(&mut self) {
        if self.on {
            self.stall_pending = true;
            self.set_power(false);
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
            // An initial power-on also reveals the restored speed’s gear on legacy models.
            self.select_speed(self.wind.active_speed());
        } else {
            self.on = false;
            self.remaining_ms = 0;
        }
    }
}
