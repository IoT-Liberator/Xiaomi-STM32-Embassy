//! Preferences shared by the sparse EEPROM and numeric radio. Each adapter
//! decodes its own input. Neither needs the other adapter's address map.
use crate::numeric::Projection;
use crate::{Appliance, Mode, Numeric, Request};
use purifier_core::Setting;
use purifier_profiles::storage::Preference;

impl<B: Projection> Appliance<Numeric<B>> {
    /// Reuse the same per-field ownership as Controller::restore_untouched.
    pub fn can_restore_setting(&self, setting: Setting) -> bool {
        self.ctl.untouched(setting)
    }

    /// The display unit lives outside the motor controller.
    pub fn can_restore_unit(&self) -> bool {
        self.has_display() && !self.io.panel.temperature_unit_requested
    }

    /// Only preferences not yet requested may be restored at boot.
    pub fn can_restore_preference(&self, preference: Preference) -> bool {
        self.can_restore_setting(match preference {
            Preference::Mode => Setting::Mode,
            Preference::Buzzer => Setting::Buzzer,
            Preference::ChildLock => Setting::ChildLock,
            Preference::Brightness if self.has_display() => Setting::Brightness,
            Preference::Brightness => return false,
            Preference::FavoriteLevel | Preference::FavoriteRpm => Setting::Favorite,
            Preference::TemperatureUnit => return self.can_restore_unit(),
        })
    }

    /// Read the accepted value in the requested representation.
    pub fn preference(&self, preference: Preference) -> Option<u16> {
        let settings = self.settings();
        Some(match preference {
            Preference::Mode => match settings.mode {
                Mode::Sleep => 1,
                Mode::Favorite => 2,
                _ => 0,
            },
            Preference::Buzzer => settings.buzzer.into(),
            Preference::ChildLock => settings.child_lock.into(),
            Preference::Brightness if self.has_display() => settings.brightness.into(),
            Preference::TemperatureUnit if self.has_display() => {
                self.io.panel.temperature_unit.into()
            }
            Preference::Brightness | Preference::TemperatureUnit => return None,
            Preference::FavoriteRpm => self.ctl.favorite_rpm()?.0,
            Preference::FavoriteLevel => settings.favorite_level.into(),
        })
    }

    /// Apply a decoded preference only after the adapter has checked its
    /// range. Every successful write takes ownership of that setting.
    pub fn apply_preference(&mut self, preference: Preference, value: u16) -> bool {
        let request = match (preference, value) {
            (Preference::Mode, 0) => Request::SetMode(Mode::Auto),
            (Preference::Mode, 1) => Request::SetMode(Mode::Sleep),
            (Preference::Mode, 2) => Request::SetMode(Mode::Favorite),
            (Preference::Buzzer, 0 | 1) => Request::SetBuzzer(value != 0),
            (Preference::ChildLock, 0 | 1) => Request::SetChildLock(value != 0),
            (Preference::Brightness, 0..=255) if self.has_display() => {
                Request::SetBrightness(value as u8)
            }
            (Preference::FavoriteRpm, _) => Request::SetFavoriteRpm(value),
            (Preference::FavoriteLevel, 0..=255) => Request::SetFavoriteLevel(value as u8),
            (Preference::TemperatureUnit, 1 | 2) if self.has_display() => {
                self.io.panel.temperature_unit = value as u8;
                self.io.panel.temperature_unit_requested = true;
                return true;
            }
            _ => return false,
        };
        self.ctl.apply(request).is_ok()
    }
}
