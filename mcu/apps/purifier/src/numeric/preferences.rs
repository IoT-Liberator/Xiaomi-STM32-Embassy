//! Preferences shared by the sparse EEPROM and numeric radio. Each adapter
//! decodes its own input. Neither needs the other adapter's address map.
use crate::numeric::Projection;
use crate::{Appliance, Mode, Numeric, Request};
use purifier_core::Setting;
use purifier_profiles::storage::Preference;

impl<I> Appliance<I> {
    /// Whether a local or radio request already owns this setting.
    pub fn can_restore_setting(&self, setting: Setting) -> bool {
        self.ctl.untouched(setting)
    }

    /// Only preferences not yet requested may be restored at boot.
    fn accepts_restored_preference(
        &self,
        preference: Preference,
        display: bool,
        unit_unset: bool,
    ) -> bool {
        self.can_restore_setting(match preference {
            Preference::Mode => Setting::Mode,
            Preference::Buzzer => Setting::Buzzer,
            Preference::ChildLock => Setting::ChildLock,
            Preference::Brightness if display => Setting::Brightness,
            Preference::Brightness => return false,
            Preference::FavoriteLevel | Preference::FavoriteRpm => Setting::Favorite,
            Preference::TemperatureUnit => return display && unit_unset,
        })
    }

    /// Read the accepted value in the requested representation.
    fn current_preference(
        &self,
        preference: Preference,
        display: bool,
        unit: Option<u16>,
    ) -> Option<u16> {
        let settings = self.settings();
        Some(match preference {
            Preference::Mode => match settings.mode {
                Mode::Sleep => 1,
                Mode::Favorite => 2,
                _ => 0,
            },
            Preference::Buzzer => settings.buzzer.into(),
            Preference::ChildLock => settings.child_lock.into(),
            Preference::Brightness if display => settings.brightness.into(),
            Preference::TemperatureUnit if display => return unit,
            Preference::Brightness | Preference::TemperatureUnit => return None,
            Preference::FavoriteRpm => self.ctl.favorite_rpm()?.0,
            Preference::FavoriteLevel => settings.favorite_level.into(),
        })
    }

    /// Apply a decoded preference only after the adapter has checked its
    /// range. Every successful write takes ownership of that setting.
    fn request_preference(&mut self, preference: Preference, value: u16, display: bool) -> bool {
        let request = match (preference, value) {
            (Preference::Mode, 0) => Request::SetMode(Mode::Auto),
            (Preference::Mode, 1) => Request::SetMode(Mode::Sleep),
            (Preference::Mode, 2) => Request::SetMode(Mode::Favorite),
            (Preference::Buzzer, 0 | 1) => Request::SetBuzzer(value != 0),
            (Preference::ChildLock, 0 | 1) => Request::SetChildLock(value != 0),
            (Preference::Brightness, 0..=255) if display => Request::SetBrightness(value as u8),
            (Preference::FavoriteRpm, _) => Request::SetFavoriteRpm(value),
            (Preference::FavoriteLevel, 0..=255) => Request::SetFavoriteLevel(value as u8),
            _ => return false,
        };
        self.ctl.apply(request).is_ok()
    }
}

impl<B: Projection> Appliance<Numeric<B>> {
    /// The display unit lives outside the motor controller.
    pub fn can_restore_unit(&self) -> bool {
        self.has_display() && !self.io.panel.temperature_unit_requested
    }

    /// Check ownership before restoring a sparse EEPROM preference.
    pub fn can_restore_preference(&self, preference: Preference) -> bool {
        self.accepts_restored_preference(
            preference,
            self.has_display(),
            !self.io.panel.temperature_unit_requested,
        )
    }

    /// Read the accepted preference in the storage codec's representation.
    pub fn preference(&self, preference: Preference) -> Option<u16> {
        self.current_preference(
            preference,
            self.has_display(),
            Some(self.io.panel.temperature_unit.into()),
        )
    }

    /// Apply a decoded storage preference or a numeric radio request.
    pub fn apply_preference(&mut self, preference: Preference, value: u16) -> bool {
        let display = self.has_display();
        if preference == Preference::TemperatureUnit && display && matches!(value, 1 | 2) {
            self.io.panel.temperature_unit = value as u8;
            self.io.panel.temperature_unit_requested = true;
            return true;
        }
        self.request_preference(preference, value, display)
    }
}

impl Appliance {
    fn has_display(&self) -> bool {
        use purifier_profiles::catalogue::Ui;
        matches!(self.io.model().product().ui, Ui::Oled(_))
    }

    /// Check ownership before restoring a sparse EEPROM preference.
    pub fn can_restore_preference(&self, preference: Preference) -> bool {
        self.accepts_restored_preference(
            preference,
            self.has_display(),
            self.io.link.model_state.unit_unset,
        )
    }

    /// Read the accepted preference in the storage codec's representation.
    pub fn preference(&self, preference: Preference) -> Option<u16> {
        let state = &self.io.link.model_state;
        let unit = (!state.unit_unset).then_some(1 + u16::from(state.fahrenheit));
        self.current_preference(preference, self.has_display(), unit)
    }

    /// Apply a decoded sparse EEPROM preference.
    pub fn apply_preference(&mut self, preference: Preference, value: u16) -> bool {
        let display = self.has_display();
        if preference == Preference::TemperatureUnit && display && matches!(value, 1 | 2) {
            self.io.link.model_state.fahrenheit = value == 2;
            self.io.link.model_state.unit_unset = false;
            return true;
        }
        self.request_preference(preference, value, display)
    }
}
