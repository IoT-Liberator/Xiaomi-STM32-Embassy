//! Product speed data and unit-local tables. No device IDs or timer resources.
use crate::{AUTO_STEPS, FAVORITE_LEVELS, Mode, Settings};
use core::num::NonZeroU16;

/// A positive nominal motor speed. Absence of a command means stop.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Rpm(NonZeroU16);

impl From<NonZeroU16> for Rpm {
    fn from(value: NonZeroU16) -> Self {
        Self(value)
    }
}
impl Rpm {
    /// Nominal RPM per Hz of the fan command clock.
    pub const RPM_PER_HZ: u16 = 4;

    /// A zero request has no running speed.
    #[must_use]
    pub const fn new(rpm: u16) -> Option<Self> {
        match NonZeroU16::new(rpm) {
            Some(n) => Some(Self(n)),
            None => None,
        }
    }

    /// The unrounded target in revolutions per minute.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0.get()
    }

    /// The clock in whole Hz, rounded down (390 rpm is 97 Hz). Not for a timer that takes
    /// fractions.
    #[must_use]
    pub const fn whole_hz(self) -> u16 {
        self.get() / Self::RPM_PER_HZ
    }

    /// Nominal RPM represented by a whole-Hz command, rounded down.
    #[must_use]
    pub const fn whole_hz_rpm(self) -> u16 {
        self.whole_hz().saturating_mul(Self::RPM_PER_HZ)
    }
}

/// Independent fresh observations. The coarse index is not a mass concentration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AirSample {
    /// Fine particles, µg/m³.
    pub pm25: Option<u16>,
    /// Dimensionless 1..=100. Present only in a frame that reports it.
    pub coarse: Option<u16>,
}

/// Inclusive upper bounds for the common coarse-index bands.
pub const COARSE_INDEX_LIMITS: [u16; 5] = [8, 16, 24, 32, 41];

/// Coarse speed-floor band based solely on a valid index in the current sample.
#[must_use]
pub fn coarse_band(coarse: Option<u16>) -> Option<usize> {
    coarse
        .filter(|value| (1..=100).contains(value))
        .map(|value| COARSE_INDEX_LIMITS.partition_point(|limit| *limit < value))
}

impl AirSample {
    /// Use the worse available band without comparing mass to a unitless index.
    #[must_use]
    pub fn band(self) -> Option<u8> {
        let fine = self
            .pm25
            .map(|pm| crate::indicator::band(pm, crate::indicator::AIR_QUALITY_PM25_LIMITS));
        fine.max(coarse_band(self.coarse).and_then(|b| u8::try_from(b).ok()))
    }
}

/// Motor speeds and panel capabilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedProfile {
    /// Highest brightness request accepted by this panel.
    pub brightness_max: u8,
    /// Active entries in level order. A direct RPM input has one reset value.
    pub favorite_rpm: &'static [u32],
    /// Clean air delivery in m³/h, one per favorite when known.
    pub cadr: Option<&'static [u32]>,
    /// Optional low, medium and high manual levels.
    pub manual_rpm: Option<[u16; 3]>,
    /// Fixed sleep target.
    pub sleep_rpm: u16,
    /// Factory level speeds for storage, MIIO and host-configured Sleep.
    /// Auto uses the two endpoints to scale the common response.
    pub auto_rpm: [u16; AUTO_STEPS],
    /// Accept validated speed levels from the unit's settings memory.
    pub per_unit_calibration: bool,
}

impl SpeedProfile {
    /// No match stays unknown. The protocol adapter chooses its own sentinel.
    #[must_use]
    pub fn favorite_index(&self, rpm: u32) -> Option<u8> {
        self.favorite_rpm
            .iter()
            .position(|v| *v == rpm)
            .and_then(|i| u8::try_from(i).ok())
    }

    /// Whole cubic metres at any speed: between two favorite levels the delivery of
    /// both in proportion, outside of them that of the nearest. 0 where it is not
    /// known.
    #[must_use]
    pub fn volume_at(&self, seconds: u32, rpm: u16) -> u32 {
        let Some(cadr) = self.cadr else { return 0 };
        let rpm = u32::from(rpm);
        let mut points = self.favorite_rpm.iter().zip(cadr).map(|(r, c)| (*r, *c));
        let Some(mut below) = points.next() else {
            return 0;
        };
        if rpm == 0 {
            return 0;
        }
        for above in points {
            if rpm < above.0 {
                let part = rpm
                    .saturating_sub(below.0)
                    .saturating_mul(above.1.saturating_sub(below.1))
                    .checked_div(above.0.saturating_sub(below.0));
                below.1 = below.1.saturating_add(part.unwrap_or(0));
                break;
            }
            below = above;
        }
        seconds.saturating_mul(below.1) / 3600
    }

    /// Settings decoded from persistent storage are checked before committing them.
    #[must_use]
    pub fn accepts(&self, settings: Settings) -> bool {
        self.favorite_rpm
            .get(usize::from(settings.favorite_level))
            .is_some()
            && settings.brightness <= self.brightness_max
            && match self.manual_rpm {
                Some(_) => {
                    (crate::FAN_LEVEL_MIN..=crate::FAN_LEVEL_MAX).contains(&settings.fan_level)
                }
                None => settings.mode != Mode::Manual,
            }
    }

    /// Copy the static defaults into bounded RAM before applying any unit calibration.
    #[must_use]
    pub fn speeds(&self) -> Option<UnitSpeeds> {
        // Validate the static profile before allocating a copy of the levels.
        // On startup the controller shares a stack with board initialization.
        let active = u8::try_from(self.favorite_rpm.len()).ok()?;
        let valid = |speeds: &[u16]| speeds.is_sorted() && !speeds.contains(&0);
        if !(1..=FAVORITE_LEVELS).contains(&self.favorite_rpm.len())
            || self
                .cadr
                .is_some_and(|c| c.len() != self.favorite_rpm.len())
            || self.sleep_rpm == 0
            || !valid(&self.auto_rpm)
            || self.manual_rpm.is_some_and(|levels| !valid(&levels))
            || !self.favorite_rpm.is_sorted()
            || self.favorite_rpm.contains(&0)
        {
            return None;
        }
        let mut favorite_rpm = [0; FAVORITE_LEVELS];
        for (out, rpm) in favorite_rpm.iter_mut().zip(self.favorite_rpm) {
            *out = u16::try_from(*rpm).ok()?;
        }
        let [minimum, .., maximum] = self.auto_rpm;
        Some(UnitSpeeds {
            favorite_rpm,
            active,
            sleep_rpm: self.sleep_rpm,
            manual_rpm: self.manual_rpm,
            sleep_curve_rpm: self.auto_rpm,
            auto_rpm: crate::curve::auto_targets(minimum, maximum),
        })
    }
}

/// Owned speeds of one unit. Inactive storage is never addressable as a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitSpeeds {
    favorite_rpm: [u16; FAVORITE_LEVELS],
    active: u8,
    /// Levels 1 through 3 when present.
    pub manual_rpm: Option<[u16; 3]>,
    /// Sleep speed with the default parameter set.
    pub sleep_rpm: u16,
    /// Factory levels retained for a custom Sleep curve.
    pub(crate) sleep_curve_rpm: [u16; AUTO_STEPS],
    /// Local speeds at the six shared Auto anchors.
    pub auto_rpm: [u16; AUTO_STEPS],
}

impl UnitSpeeds {
    /// Replace the six factory levels with calibrated nominal RPM. Keep the
    /// profile's Favorite levels and use the calibrated extremes for Auto.
    /// The storage reader validates the input encoding before calibration.
    #[must_use]
    pub fn with_calibrated_levels(
        mut self,
        levels: [u16; AUTO_STEPS],
        minimum: Rpm,
        maximum: Rpm,
    ) -> Option<Self> {
        if minimum > maximum || levels.contains(&0) {
            return None;
        }
        let levels = levels.map(|rpm| rpm.clamp(minimum.get(), maximum.get()));
        if !levels.is_sorted() {
            return None;
        }
        let [sleep, one, _, two, three, high] = levels;
        self.sleep_rpm = sleep;
        self.manual_rpm = self.manual_rpm.map(|_| [one, two, three]);
        self.sleep_curve_rpm = levels;
        self.auto_rpm = crate::curve::auto_targets(sleep, high);
        Some(self)
    }

    /// The active part of the unit table.
    #[must_use]
    pub fn favorites(&self) -> &[u16] {
        self.favorite_rpm
            .get(..usize::from(self.active))
            .unwrap_or_default()
    }

    pub(crate) fn fixed_demand(&self, settings: Settings) -> Option<Rpm> {
        let rpm = match settings.mode {
            Mode::Auto | Mode::Sleep => return None,
            Mode::Favorite => *self.favorites().get(usize::from(settings.favorite_level))?,
            Mode::Manual => *self
                .manual_rpm?
                .get(usize::from(settings.fan_level.checked_sub(1)?))?,
        };
        Rpm::new(rpm)
    }
}
