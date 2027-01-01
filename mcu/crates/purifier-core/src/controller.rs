//! Keeps panel and host requests, calibrated speeds and curve parameters.
//! `CurveRun` in `purifier-runtime` converts air readings into Auto and Sleep demand.
use crate::curve::CurveParams;
use crate::profile::{Rpm, SpeedProfile, UnitSpeeds};
use crate::settings::{
    BRIGHTNESS_MAX, FAN_LEVEL_MAX, FAN_LEVEL_MIN, FAVORITE_LEVEL_MAX, FAVORITE_RPM, Mode, Reject,
    Request, Settings,
};

mod curve_commands;
pub use curve_commands::{CurveReject, CurveSlot};

/// Cause of the last effective mode change, as reported in `91:30`.
pub const CAUSE_INTENT: u8 = 0;
/// A mode change by a context switch (`91:32` without start).
pub const CAUSE_CONTEXT: u8 = 1;

/// Independent ownership of a preference during the boot read. Favorite
/// level and RPM are two wire encodings of the same requested setting.
#[derive(Clone, Copy)]
#[repr(u8)]
pub enum Setting {
    /// Requested power, subject to interlocks.
    Power = 1,
    /// Operating mode.
    Mode = 2,
    /// Selected level in Manual.
    FanLevel = 4,
    /// Selected Favorite speed or level.
    Favorite = 8,
    /// Child lock.
    ChildLock = 16,
    /// Key tones.
    Buzzer = 32,
    /// Display brightness.
    Brightness = 64,
}

const fn setting(request: Request) -> Setting {
    match request {
        Request::SetPower(_) => Setting::Power,
        Request::SetMode(_) => Setting::Mode,
        Request::SetFanLevel(_) => Setting::FanLevel,
        Request::SetFavoriteLevel(_) | Request::SetFavoriteRpm(_) => Setting::Favorite,
        Request::SetChildLock(_) => Setting::ChildLock,
        Request::SetBuzzer(_) => Setting::Buzzer,
        Request::SetBrightness(_) => Setting::Brightness,
    }
}

const fn field(request: Request) -> u8 {
    setting(request) as u8
}

/// Owns requested settings and a validated speed table.
#[derive(Clone)]
pub struct Controller {
    settings: Settings,
    requested: u8,
    speeds: Option<UnitSpeeds>,
    calibrated: bool,
    brightness_max: u8,
    mode_gen: u16,
    last_mode_cause: u8,
    /// Power was off at some point since the flag was last taken.
    power_dip: bool,
    auto: CurveSlot,
    auto_response: crate::curve::Response,
    sleep: CurveSlot,
    /// Favorite speed that overrides the current level.
    favorite_rpm: Option<Rpm>,
}
impl Controller {
    /// Clamp initial settings to device ranges.
    #[must_use]
    pub fn new(initial: Settings, table: Option<UnitSpeeds>) -> Self {
        Self::with_speeds(initial, table, true, BRIGHTNESS_MAX)
    }

    fn with_speeds(
        mut initial: Settings,
        speeds: Option<UnitSpeeds>,
        calibrated: bool,
        brightness_max: u8,
    ) -> Self {
        initial.fan_level = initial.fan_level.clamp(FAN_LEVEL_MIN, FAN_LEVEL_MAX);
        initial.favorite_level = initial.favorite_level.min(FAVORITE_LEVEL_MAX);
        initial.brightness = initial.brightness.min(brightness_max);
        Self {
            settings: initial,
            requested: 0,
            speeds,
            calibrated,
            brightness_max,
            mode_gen: 0,
            last_mode_cause: CAUSE_INTENT,
            power_dip: !initial.power,
            auto_response: crate::curve::Response::Anchored,
            auto: CurveSlot {
                rev: 0,
                params: CurveParams::AUTO_DEFAULT,
            },
            sleep: CurveSlot {
                rev: 0,
                params: CurveParams::SLEEP_DEFAULT,
            },
            favorite_rpm: None,
        }
    }
    /// Restore settings for a product without coercing unsupported levels or modes.
    #[must_use]
    pub fn for_profile(
        initial: Settings,
        profile: &'static SpeedProfile,
        brightness_max: u8,
    ) -> Option<Self> {
        if initial.brightness > brightness_max || !profile.accepts(initial) {
            return None;
        }
        Some(Self::with_speeds(
            initial,
            Some(profile.speeds()?),
            profile.per_unit_calibration,
            brightness_max,
        ))
    }

    /// Whether this controller supports the three-level Manual mode.
    #[must_use]
    pub fn has_manual(&self) -> bool {
        self.speeds.is_none_or(|table| table.manual_rpm.is_some())
    }

    /// Requested Manual or Favorite speed before safety checks.
    #[must_use]
    pub fn fixed_demand(&self) -> Option<Rpm> {
        let table = self.speeds.as_ref()?;
        if !self.settings.power {
            return None;
        }
        if self.settings.mode == Mode::Favorite && self.favorite_rpm.is_some() {
            return self.favorite_rpm;
        }
        table.fixed_demand(self.settings)
    }

    /// Favorite speed and whether it is taken from a level.
    #[must_use]
    pub fn favorite_rpm(&self) -> Option<(u16, bool)> {
        let table = self.speeds.as_ref()?;
        match self.favorite_rpm {
            Some(rpm) => Some((rpm.get(), false)),
            None => table
                .favorites()
                .get(usize::from(self.settings.favorite_level))
                .map(|&rpm| (rpm, true)),
        }
    }

    /// Replace the per-unit motor calibration. None stops the fan.
    pub fn set_table(&mut self, table: Option<UnitSpeeds>) {
        if self.calibrated {
            self.speeds = table;
        }
    }

    /// Restore the Favorite speed from the product's calibration.
    pub fn set_calibrated_favorite(&mut self, rpm: Option<Rpm>) {
        self.favorite_rpm = rpm;
    }
    /// A valid command wins over the corresponding stored field, even when
    /// the request repeated a default. GET, invalid input and other settings
    /// cannot take ownership. Both display families use this rule.
    #[must_use]
    pub const fn untouched(&self, setting: Setting) -> bool {
        self.requested & setting as u8 == 0
    }

    /// Restore the decoded settings once, when the startup read finishes.
    /// Keep every field already set through an accepted command. Returns
    /// whether a local or host favorite superseded the stored calibration.
    pub fn restore_untouched(&mut self, saved: Settings) -> bool {
        let favorite = Request::SetFavoriteLevel(saved.favorite_level);
        let requested = self.requested;
        for request in [
            Request::SetMode(saved.mode),
            Request::SetFanLevel(saved.fan_level),
            favorite,
            Request::SetBrightness(saved.brightness),
            Request::SetChildLock(saved.child_lock),
            Request::SetBuzzer(saved.buzzer),
            Request::SetPower(saved.power),
        ] {
            if self.untouched(setting(request)) {
                let _ = self.apply(request);
            }
        }
        // The decoder uses the same validation as a live request. Loading
        // a default must never claim ownership of an erased EEPROM word.
        self.requested = requested;
        !self.untouched(Setting::Favorite)
    }

    /// Apply an absolute, idempotent request.
    ///
    /// # Errors
    /// Returns `OutOfRange` for invalid levels or brightness.
    pub fn apply(&mut self, r: Request) -> Result<bool, Reject> {
        let mut next = self.settings;
        let mut favorite = self.favorite_rpm;
        match r {
            Request::SetPower(v) => next.power = v,
            Request::SetMode(v) if v != Mode::Manual || self.has_manual() => next.mode = v,
            Request::SetFanLevel(v)
                if self.has_manual() && (FAN_LEVEL_MIN..=FAN_LEVEL_MAX).contains(&v) =>
            {
                next.fan_level = v;
            }
            Request::SetFavoriteLevel(v)
                if self
                    .speeds
                    .as_ref()
                    .map_or(v <= FAVORITE_LEVEL_MAX, |table| {
                        usize::from(v) < table.favorites().len()
                    }) =>
            {
                next.favorite_level = v;
                favorite = None;
            }
            Request::SetFavoriteRpm(v) if FAVORITE_RPM.contains(&v) => {
                let Some(table) = self.speeds.as_ref() else {
                    return Err(Reject::OutOfRange);
                };
                let level = table.favorites().iter().position(|&rpm| rpm == v);
                if let Some(level) = level.and_then(|i| u8::try_from(i).ok()) {
                    next.favorite_level = level;
                    favorite = None;
                } else {
                    favorite = Rpm::new(v);
                }
            }
            Request::SetChildLock(v) => next.child_lock = v,
            Request::SetBuzzer(v) => next.buzzer = v,
            Request::SetBrightness(v) if v <= self.brightness_max => next.brightness = v,
            _ => return Err(Reject::OutOfRange),
        }
        self.requested |= field(r);
        if matches!(r, Request::SetPower(_) | Request::SetMode(_)) {
            // Every accepted power or mode intent, also one that changes nothing.
            self.mode_gen = self.mode_gen.wrapping_add(1);
        }
        let speed = favorite != self.favorite_rpm;
        self.favorite_rpm = favorite;
        Ok(self.commit(next, CAUSE_INTENT) || speed)
    }
    fn commit(&mut self, next: Settings, cause: u8) -> bool {
        if next.mode != self.settings.mode {
            self.last_mode_cause = cause;
        }
        if !next.power {
            self.power_dip = true;
        }
        let changed = next != self.settings;
        self.settings = next;
        changed
    }
    /// Generation of the mode intent: grows, wrapping, with every accepted power or mode intent.
    #[must_use]
    pub const fn mode_gen(&self) -> u16 {
        self.mode_gen
    }
    /// [`CAUSE_CONTEXT`] when the last effective mode change came from a context switch, else
    /// [`CAUSE_INTENT`].
    #[must_use]
    pub const fn last_mode_cause(&self) -> u8 {
        self.last_mode_cause
    }
    /// Whether power is off, or was off at some point since the previous call.
    pub fn take_power_dip(&mut self) -> bool {
        let dip = self.power_dip || !self.settings.power;
        self.power_dip = false;
        dip
    }
    /// Current settings.
    #[must_use]
    pub const fn settings(&self) -> Settings {
        self.settings
    }
}
