//! 3C and 4 Lite control with segment displays. This code is exercised on
//! the host and in CortexSim. These boards have no installation target.
mod display;
pub use display::Display;
mod properties;
mod telemetry;
use miot_session::Identity;
pub use purifier_core::air::PM_STALE_MS;
use purifier_core::{Mode, Settings};
use purifier_f0_boards::{BoardProfile, Controls, KeyLayout};
use telemetry::Telemetry;

/// The bands describe settled measurements. No hysteresis was visible
/// during the rising and falling sweeps at the tested cadence.
struct Bands {
    upper: [u16; 5],
    hz: [u16; 6],
}
const THREE_C: Bands = Bands {
    upper: [35, 74, 115, 149, 249],
    hz: [97, 212, 312, 400, 425, 500],
};
const FOUR_LITE: Bands = Bands {
    upper: [20, 35, 55, 100, 150],
    hz: [105, 130, 230, 279, 379, 474],
};
const FAVORITE_HZ: [u16; 15] = [
    105, 130, 155, 180, 205, 230, 254, 279, 305, 329, 355, 379, 405, 448, 474,
];

/// A held key remains cancelled until it is physically released.
#[derive(Clone, Copy)]
enum Press {
    Released,
    Held(u64),
    Cancelled,
}

/// Controls and sampled values. No constructor can start the fan.
#[derive(Clone)]
pub struct Controller {
    board: &'static BoardProfile,
    settings: Settings,
    favorite_rpm: u16,
    keys: [Press; 2],
    open: bool,
    stalled: bool,
    pm: Option<u16>,
    climate: Option<(i16, u8)>,
    telemetry: Telemetry,
    event: Option<(u16, u16)>,
    display_enabled: bool,
    wake_display: bool,
    temperature_unit: u8,
    filter_reset: bool,
}

impl Controller {
    /// Start with volatile settings only. EEPROM writes await validation of the records.
    pub fn new(board: &'static BoardProfile) -> Self {
        let indexed = board.controls == Controls::Indexed;
        Self {
            board,
            settings: Settings {
                brightness: if indexed { 2 } else { 8 },
                favorite_level: 14,
                ..Settings::FACTORY
            },
            favorite_rpm: 2000,
            keys: [Press::Released; 2],
            open: false,
            stalled: false,
            pm: None,
            climate: None,
            telemetry: Telemetry::new(board),
            event: None,
            display_enabled: true,
            wake_display: false,
            temperature_unit: 1,
            filter_reset: false,
        }
    }

    /// The simulated identity, separate from the installable image registry.
    pub fn identity(&self) -> Identity {
        Identity {
            model: self.board.radio_id,
            version: self.board.stock_version,
            ble: self.board.ble,
        }
    }

    fn indexed(&self) -> bool {
        self.board.controls == Controls::Indexed
    }

    /// Requested settings, before applying the contact and stall interlocks.
    pub fn settings(&self) -> Settings {
        self.settings
    }

    /// An opening cancels the last power request even with locked controls.
    pub fn contact(&mut self, open: bool) {
        if open && !self.open {
            if self.indexed() {
                self.telemetry.filter_contact_opened = true;
            }
            if self.settings.power && self.reports_enabled() {
                self.event = Some((9, 3));
            }
            self.power(false);
        }
        self.open = open;
    }

    /// Inhibit remote restarts until a local acknowledgement.
    pub fn stall(&mut self) {
        self.stalled = true;
        self.power(false);
        if self.reports_enabled() {
            self.event = Some((9, 1));
        }
    }

    fn power(&mut self, on: bool) {
        let power = on && !self.open && !self.stalled;
        if power != self.settings.power {
            self.schedule_power_report(power);
            self.settings.power = power;
        }
        if !self.settings.power {
            self.wake_display = false;
            for key in &mut self.keys {
                if matches!(key, Press::Held(_)) {
                    *key = Press::Cancelled;
                }
            }
        }
    }

    /// Validated PM2.5 in micrograms per cubic metre. None means unavailable.
    pub fn particles(&mut self, pm: Option<u16>) {
        self.pm = pm;
    }

    /// Temperature in whole degrees C and relative humidity in percent.
    pub fn environment(&mut self, climate: Option<(i16, u8)>) {
        self.climate = climate;
    }

    /// Fan command in Hz, independent of any conversion to rotor speed.
    pub fn clock_hz(&self) -> u16 {
        if !self.settings.power || self.open || self.stalled {
            return 0;
        }
        let bands = if self.indexed() { &FOUR_LITE } else { &THREE_C };
        match self.settings.mode {
            Mode::Auto => {
                bands.hz[bands
                    .upper
                    .partition_point(|&limit| limit < self.pm.unwrap_or(0))]
            }
            Mode::Sleep => bands.hz[0],
            Mode::Favorite if self.indexed() => {
                FAVORITE_HZ[usize::from(self.settings.favorite_level)]
            }
            Mode::Favorite => self.favorite_rpm / 4,
            Mode::Manual => 0,
        }
    }

    fn cycle_mode(&mut self) {
        self.settings.mode = match self.settings.mode {
            Mode::Auto => Mode::Sleep,
            Mode::Sleep => Mode::Favorite,
            _ => Mode::Auto,
        };
    }

    /// Sample after checking the contact and feedback. A press spanning
    /// a stop cannot count as a fresh acknowledgement, even after closure.
    pub fn sample_keys(&mut self, now_ms: u64, down: [bool; 2]) {
        for (index, pressed) in down.into_iter().enumerate() {
            if pressed {
                if self.open {
                    self.keys[index] = Press::Cancelled;
                } else if matches!(self.keys[index], Press::Released) {
                    self.keys[index] = Press::Held(now_ms);
                }
            } else if let Press::Held(start) =
                core::mem::replace(&mut self.keys[index], Press::Released)
            {
                let elapsed = now_ms.saturating_sub(start);
                if elapsed >= 30 {
                    self.release(index, elapsed);
                }
            }
        }
    }

    /// Apply a debounced key release in board order. The first 3C combines
    /// power and mode. Only the later 3C toggled lock with a five-second hold.
    pub fn release(&mut self, key: usize, held_ms: u64) {
        if self.board.key_layout == KeyLayout::ModeWithLock && key == 1 && held_ms >= 5000 {
            self.settings.child_lock = !self.settings.child_lock;
            return;
        }
        if self.settings.child_lock || key > 1 || self.open {
            return;
        }
        if self.board.key_layout == KeyLayout::Combined && key == 0 && held_ms >= 2000 {
            self.power(false);
            return;
        }
        if held_ms >= 2000 {
            return;
        }
        if key == 0 && !self.settings.power {
            self.stalled = false;
            self.power(true);
        } else if self.board.key_layout == KeyLayout::Combined {
            if key == 0 {
                self.cycle_mode()
            } else {
                self.settings.brightness = match self.settings.brightness {
                    8 => 3,
                    3 => 0,
                    _ => 8,
                };
            }
        } else if key == 0 {
            self.power(false);
        } else if self.settings.power {
            if self.board.key_layout == KeyLayout::ModeWithWake
                && self.settings.brightness == 0
                && !self.wake_display
            {
                self.wake_display = true;
            } else {
                self.cycle_mode();
            }
        }
    }
}
