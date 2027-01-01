//! Smartmi standing fan settings and protocol state for host simulation.
//!
//! A demand describes the user's request. The application cannot energize a
//! motor, select a pin mode, or enter a bootloader.
#![no_std]
#![forbid(unsafe_code)]

#[path = "../../../products/fan/mod.rs"]
pub mod products;

mod panel;
mod properties;
mod settings;
mod wind;

pub use panel::PanelAction;
use products::ProductSpec;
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

/// A fan climate reading provided by a sensor adapter or simulation.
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
    product: &'static ProductSpec,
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
    pub const fn new(product: &'static ProductSpec) -> Self {
        let controls = product.controls;
        Self {
            product,
            on: false,
            wind: Wind::at_boot(Mode::Straight, Speed::Gear(1), controls.show_gear_on_boot),
            oscillating: false,
            angle: controls.max_angle,
            child_lock: false,
            buzzer: controls.buzzer.max(),
            brightness: controls.brightness_at_boot,
            remaining_ms: 0,
            climate: None,
            stall_pending: false,
        }
    }

    /// Physical observations and controls for this fan.
    pub const fn product(&self) -> &'static ProductSpec {
        self.product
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

    /// Cancel demand and the off timer without changing user preferences.
    pub fn cancel_request(&mut self) {
        self.set_power(false);
    }

    /// Cancel a running request and queue the observed stall notification.
    /// The simulator supplies the diagnosis. No raw feedback threshold is assumed.
    pub fn report_stall(&mut self) {
        if self.on {
            self.stall_pending = true;
            self.set_power(false);
        }
    }

    /// Supply or clear a reading on boards with an identified climate path.
    pub fn observe_climate(&mut self, reading: Option<Climate>) {
        if self
            .product
            .board
            .main_i2c
            .addresses_for(fan_boards::I2cRole::Sht3xProbe)
            .next()
            .is_some()
        {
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
            // An initial power-on also reveals the restored speed’s gear if it was hidden.
            self.select_speed(self.wind.active_speed());
        } else {
            self.on = false;
            self.remaining_ms = 0;
        }
    }
}

#[cfg(test)]
mod product_tests;
