//! Keeps panel and host requests, calibrated speeds and curve parameters.
//! `CurveRun` in `purifier-runtime` converts air readings into Auto and Sleep demand.
use crate::curve::CurveParams;
use crate::hz_speed_table::SpeedTable;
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

/// The 3H stores per-unit clock frequencies. Other models use nominal RPM.
#[derive(Clone, Copy)]
enum SpeedSource {
    CalibratedClock,
    Nominal(&'static SpeedProfile),
}

// Accepted commands win over the settings read asynchronously at boot,
// including an idempotent command such as On while the unit reports On.
const fn field(request: Request) -> u8 {
    match request {
        Request::SetPower(_) => 1,
        Request::SetMode(_) => 2,
        Request::SetFanLevel(_) => 4,
        Request::SetFavoriteLevel(_) | Request::SetFavoriteRpm(_) => 8,
        Request::SetChildLock(_) => 16,
        Request::SetBuzzer(_) => 32,
        Request::SetBrightness(_) => 64,
    }
}

/// Owns requested settings and a validated speed table.
#[derive(Clone)]
pub struct Controller {
    settings: Settings,
    requested: u8,
    speeds: Option<UnitSpeeds>,
    source: SpeedSource,
    pm25_limits: [u16; 5],
    mode_gen: u16,
    last_mode_cause: u8,
    /// Power was off at some point since the flag was last taken.
    power_dip: bool,
    auto: CurveSlot,
    sleep: CurveSlot,
    /// Favorite speed that overrides the current level.
    favorite_rpm: Option<Rpm>,
}
impl Controller {
    /// Clamp initial settings to device ranges.
    #[must_use]
    pub fn new(initial: Settings, table: Option<SpeedTable>) -> Self {
        Self::with_brightness(initial, table, BRIGHTNESS_MAX)
    }

    fn with_brightness(
        mut initial: Settings,
        table: Option<SpeedTable>,
        brightness_max: u8,
    ) -> Self {
        initial.fan_level = initial.fan_level.clamp(FAN_LEVEL_MIN, FAN_LEVEL_MAX);
        initial.favorite_level = initial.favorite_level.min(FAVORITE_LEVEL_MAX);
        initial.brightness = initial.brightness.min(brightness_max);
        Self {
            settings: initial,
            requested: 0,
            speeds: table.map(|t| UnitSpeeds::from_clock(t.0)),
            source: SpeedSource::CalibratedClock,
            pm25_limits: display_limits(table),
            mode_gen: 0,
            last_mode_cause: CAUSE_INTENT,
            power_dip: !initial.power,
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
    pub fn for_profile(initial: Settings, profile: &'static SpeedProfile) -> Option<Self> {
        if !profile.accepts(initial) {
            return None;
        }
        let mut controller = Self::with_brightness(initial, None, profile.brightness_max);
        if !profile.calibrated_clock {
            controller.source = SpeedSource::Nominal(profile);
        }
        controller.pm25_limits = profile.pm25_limits;
        controller.speeds = Some(profile.speeds()?);
        Some(controller)
    }

    /// Service 91 and the 3H curve use whole clock Hz. Demand and the
    /// motor supervisor use RPM regardless of this wire resolution.
    #[must_use]
    pub const fn rpm_per_curve_unit(&self) -> u16 {
        match self.source {
            SpeedSource::CalibratedClock => Rpm::RPM_PER_HZ,
            SpeedSource::Nominal(_) => 1,
        }
    }

    fn brightness_max(&self) -> u8 {
        match self.source {
            SpeedSource::CalibratedClock => BRIGHTNESS_MAX,
            SpeedSource::Nominal(profile) => profile.brightness_max,
        }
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

    /// Replace the 3H settings-memory calibration. None stops the fan.
    pub fn set_table(&mut self, table: Option<SpeedTable>) {
        if matches!(self.source, SpeedSource::CalibratedClock) {
            self.speeds = table.map(|t| UnitSpeeds::from_clock(t.0));
            self.pm25_limits = display_limits(table);
        }
    }

    /// Model-specific fine-particle bands used for display and reporting.
    #[must_use]
    pub const fn pm25_limits(&self) -> [u16; 5] {
        self.pm25_limits
    }

    /// Restore the 3H favorite from its calibrated clock value.
    pub fn set_favorite_hz(&mut self, hz: Option<u16>) {
        self.favorite_rpm = hz
            .and_then(|v| v.checked_mul(Rpm::RPM_PER_HZ))
            .and_then(Rpm::new);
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
            if requested & field(request) == 0 {
                let _ = self.apply(request);
            }
        }
        requested & field(favorite) != 0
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
            Request::SetBrightness(v) if v <= self.brightness_max() => next.brightness = v,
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

fn display_limits(table: Option<SpeedTable>) -> [u16; 5] {
    if let Some(table) = table {
        table.0.indicator_limits
    } else {
        crate::indicator::MB3_PM25_LIMITS
    }
}
