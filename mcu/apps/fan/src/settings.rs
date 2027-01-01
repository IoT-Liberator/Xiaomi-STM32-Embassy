//! Settings carried across a simulated cold start. The simulator owns model
//! identity, version and integrity checks. The bytes here are independent of
//! the physical EEPROM layout.

use crate::products::{Lock, Percentage};
use crate::{Fan, Mode, Speed, Wind, properties::Setting};
use smartmi_link::Reference;

// One bit per encoded byte. The two bytes of a speed request always travel
// together, even when the value happens to match the current preset.
const SPEED: u8 = 0b11;
const MODE: u8 = 1 << 2;
const SWING: u8 = 1 << 3;
const ANGLE: u8 = 1 << 4;
const BRIGHTNESS: u8 = 1 << 5;
const BUZZER: u8 = 1 << 6;
const LOCK: u8 = 1 << 7;

impl Fan {
    pub(crate) fn numeric_settings_mask(&self, siid: u16, piid: u16) -> u8 {
        self.settings_mask(Setting::numeric(siid, piid))
    }

    pub(crate) fn legacy_settings_mask(&self, name: &str) -> u8 {
        self.settings_mask(Setting::legacy(name))
    }

    pub(super) fn settings_mask(&self, field: Option<Setting>) -> u8 {
        let checkpoint = self.product.controls.lock != Lock::Volatile;
        match field {
            Some(Setting::Power) if checkpoint && !self.on => LOCK,
            Some(Setting::ChildLock) if checkpoint => LOCK,
            Some(Setting::Gear) => SPEED,
            Some(Setting::Speed)
                if self.product.controls.percentage == Percentage::StartInSelectedMode =>
            {
                SPEED
            }
            // A zero natural level returns to straight wind at the same speed.
            Some(Setting::NaturalLevel) if self.wind.mode == Mode::Straight => MODE,
            Some(Setting::Speed | Setting::NaturalLevel) => SPEED | MODE,
            Some(Setting::Mode) => MODE,
            Some(Setting::Swing) => SWING,
            Some(Setting::Angle) => ANGLE | SWING,
            Some(Setting::Brightness) => BRIGHTNESS,
            Some(Setting::Buzzer) => BUZZER,
            _ => 0,
        }
    }

    /// The running-lock byte can also change on timer expiry or a stop
    /// requested by supervision, outside the property protocol.
    pub fn running_lock_mask(&self) -> u8 {
        if self.product.controls.lock != Lock::Volatile && self.on && self.child_lock {
            LOCK
        } else {
            0
        }
    }

    /// Save a speed request without converting a percentage to a preset.
    /// The last byte records whether the lock was set while running. The
    /// simulated record never requests power or restores a shutdown timer.
    pub fn settings(&self) -> [u8; 8] {
        let (kind, value) = match self.wind.active_speed() {
            Speed::Gear(gear) => (0, gear),
            Speed::Percent(percent) => (1, percent),
        };
        [
            kind,
            value,
            u8::from(self.wind.mode == Mode::Natural),
            u8::from(self.oscillating),
            self.angle,
            self.brightness,
            self.buzzer,
            u8::from(self.running_lock_mask() != 0),
        ]
    }

    /// Simulate a cold start with no response from the memory peer. An
    /// erased device has different defaults. Losing storage during a live
    /// session must never call this reset path.
    pub fn start_without_storage(&mut self) {
        *self = Self::new(self.product);
        self.buzzer = 0;
        self.brightness = 0;
        self.wind.mode = self.product.controls.mode_without_storage;
        self.angle = self.product.controls.angle_without_storage;
    }

    /// Import preferences after a boot without storage. The caller supplies
    /// a validated cold start for this model and the union of accepted field
    /// masks. Power, timers, observations and pending events stay live.
    pub fn restore_untouched(&mut self, saved: &Self, touched: u8) {
        if saved.product.identity.id != self.product.identity.id {
            return;
        }
        if touched & SPEED == 0 {
            let speed = saved.wind.active_speed();
            if self.wind.gear(self.product.gears) == 0 {
                self.wind = Wind::at_boot(
                    self.wind.mode,
                    speed,
                    self.product.controls.show_gear_on_boot,
                );
            } else {
                self.wind.select(speed);
            }
        }
        if touched & MODE == 0 {
            self.wind.mode = saved.wind.mode;
        }
        if touched & SWING == 0 {
            self.oscillating = saved.oscillating;
        }
        if touched & ANGLE == 0 {
            self.angle = saved.angle;
        }
        if touched & BRIGHTNESS == 0 {
            self.brightness = saved.brightness;
        }
        if touched & BUZZER == 0 {
            self.buzzer = saved.buzzer;
        }
        if self.product.controls.lock != Lock::Volatile && touched & LOCK == 0 {
            self.child_lock = saved.child_lock;
        }
    }

    /// Restore a simulated cold start without assuming a revision-specific
    /// lock policy. The fan starts off with its controls unlocked.
    /// Invalid settings leave the current session untouched.
    pub fn restore_settings(&mut self, data: [u8; 8]) -> bool {
        self.restore(data, false)
    }

    /// Select the child-lock behavior observed for a particular firmware
    /// revision. In the simulated EEPROM, changing only the saved running
    /// state changed the ZA5 0018 result. A running fan retained the lock
    /// across the interruption. Both revisions cleared it after an ordinary
    /// shutdown, and 0024 also cleared it after interruption. All replacement
    /// profiles start off. A mismatched revision leaves the session untouched.
    pub fn restore_settings_for(&mut self, reference: Reference, data: [u8; 8]) -> bool {
        if *reference.protocol() != self.product.protocol {
            return false;
        }
        let keep_lock = matches!(self.product.controls.lock,
            Lock::Checkpoint { restore_in } if restore_in == *reference.revision());
        self.restore(data, keep_lock)
    }

    fn restore(&mut self, data: [u8; 8], keep_lock: bool) -> bool {
        let [kind, value, natural, swing, angle, brightness, buzzer, lock] = data;
        let speed = match (kind, value) {
            (0, 1..) if value <= self.product.gear_count() => Speed::Gear(value),
            (1, 1..=100) => Speed::Percent(value),
            _ => return false,
        };
        let mode = match natural {
            0 => Mode::Straight,
            1 => Mode::Natural,
            _ => return false,
        };
        let controls = self.product.controls;
        if swing > 1
            || !(controls.min_angle..=controls.max_angle).contains(&angle)
            || brightness > controls.brightness_max
            || lock > u8::from(controls.lock != Lock::Volatile)
        {
            return false;
        }
        // A three-level buzzer normalizes an enabled preference to full volume.
        let Some(buzzer) = controls.buzzer.at_boot(buzzer) else {
            return false;
        };
        // Apply the complete record in one step. The same constructor as a
        // blank boot clears any pending shutdown and stale climate reading.
        *self = Self {
            wind: Wind::at_boot(mode, speed, controls.show_gear_on_boot),
            oscillating: swing == 1,
            angle,
            brightness,
            buzzer,
            child_lock: keep_lock && lock == 1,
            ..Self::new(self.product)
        };
        true
    }
}
