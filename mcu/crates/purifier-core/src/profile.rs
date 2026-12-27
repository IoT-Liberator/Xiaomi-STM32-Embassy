//! Product speed data and unit-local tables. No device IDs or timer resources.
use crate::{AUTO_STEPS, FAVORITE_LEVELS, Mode, Settings};
use core::{cmp::Ordering, num::NonZeroU16};

/// A positive nominal motor speed. Absence of a command means stop.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Rpm(NonZeroU16);

impl From<NonZeroU16> for Rpm {
    fn from(value: NonZeroU16) -> Self {
        Self(value)
    }
}
impl Rpm {
    /// Nominal RPM per Hz of the fan command clock. The 3H also uses
    /// whole clock Hz for its stored speeds and service 91 curve.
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
}

/// Independent fresh observations. The coarse index is not a mass concentration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AirSample {
    /// Fine particles, µg/m³.
    pub pm25: Option<u16>,
    /// Dimensionless 1..=100. Only interpreted by dual-input products.
    pub coarse: Option<u16>,
}

/// Stock data and Auto policy for one product. The ordinal is local to this table.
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
    /// Target for each band.
    pub auto_rpm: [u16; AUTO_STEPS],
    /// An additional Auto step between clean air and the first band (3H).
    pub auto_low_rpm: Option<u16>,
    /// Inclusive upper PM2.5 limits.
    pub pm25_limits: [u16; 5],
    /// Inclusive upper coarse-index limits.
    pub coarse_limits: Option<[u16; 5]>,
    /// PM2.5 from which Auto runs its highest speed.
    pub top_from: u16,
    /// Within this distance of a PM2.5 limit Auto ends its change one step early.
    pub margin: u16,
    /// Auto looks at the air in this interval while its speed fits. 0: at each reading.
    pub interval_ms: u64,
    /// Hold after the last sensor frame matching the active band, in milliseconds.
    pub hold_ms: u64,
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

    /// Fresh observations map independently to ordinals before selecting the higher one.
    #[must_use]
    pub fn band(&self, sample: AirSample) -> Option<usize> {
        let fine = sample
            .pm25
            .map(|pm| self.pm25_limits.partition_point(|v| *v < pm));
        let coarse = self
            .coarse_limits
            .zip(sample.coarse.filter(|v| (1..=100).contains(v)))
            .map(|(limits, value)| limits.partition_point(|v| *v < value));
        fine.max(coarse)
    }

    /// Whether a reading is so close to a limit that Auto does not cross it yet.
    fn near_limit(&self, pm: u16) -> bool {
        self.margin > 0
            && self.pm25_limits.iter().enumerate().any(|(i, limit)| {
                // The way down to the lowest step is shorter.
                let below = if i == 0 { FIRST_BELOW } else { self.margin };
                (limit.saturating_sub(below)..=limit.saturating_add(self.margin)).contains(&pm)
            })
    }

    /// Copy the static defaults into bounded RAM before applying any unit calibration.
    #[must_use]
    pub fn speeds(&self) -> Option<UnitSpeeds> {
        if self
            .cadr
            .is_some_and(|c| c.len() != self.favorite_rpm.len())
            || !self.pm25_limits.is_sorted_by(|a, b| a < b)
            || self
                .coarse_limits
                .is_some_and(|v| !v.is_sorted_by(|a, b| a < b))
        {
            return None;
        }
        let mut table = UnitSpeeds {
            favorite_rpm: [0; FAVORITE_LEVELS],
            active: u8::try_from(self.favorite_rpm.len()).ok()?,
            sleep_rpm: self.sleep_rpm,
            manual_rpm: self.manual_rpm,
            auto_rpm: self.auto_rpm,
        };
        for (out, rpm) in table.favorite_rpm.iter_mut().zip(self.favorite_rpm) {
            *out = u16::try_from(*rpm).ok()?;
        }
        table.valid_for(self).then_some(table)
    }
}

/// Owned speeds of one unit. Inactive storage is never addressable as a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitSpeeds {
    favorite_rpm: [u16; FAVORITE_LEVELS],
    active: u8,
    /// Levels 1 through 3 when present.
    pub manual_rpm: Option<[u16; 3]>,
    /// Sleep target and fallback without observations.
    pub sleep_rpm: u16,
    /// Speeds in Auto band order.
    pub auto_rpm: [u16; AUTO_STEPS],
}

impl UnitSpeeds {
    /// Convert a validated 3H timer table once, on load or calibration.
    pub(crate) fn from_clock(raw: crate::SpeedTableRaw) -> Self {
        let rpm = |hz: u16| hz.saturating_mul(Rpm::RPM_PER_HZ);
        Self {
            favorite_rpm: raw.favorite_hz.map(rpm),
            active: crate::FAVORITE_LEVEL_MAX + 1,
            manual_rpm: Some(raw.manual_hz.map(rpm)),
            sleep_rpm: rpm(raw.sleep_hz),
            auto_rpm: raw.auto_steps.map(|step| rpm(step.hz)),
        }
    }

    /// The active part of the unit table.
    #[must_use]
    pub fn favorites(&self) -> &[u16] {
        self.favorite_rpm
            .get(..usize::from(self.active))
            .unwrap_or_default()
    }

    pub(crate) fn valid_for(&self, profile: &SpeedProfile) -> bool {
        let nonzero_sorted = |s: &[u16]| !s.is_empty() && s.is_sorted() && !s.contains(&0);
        matches!(self.active, 1 | 12 | 15)
            && self.favorites().len() == profile.favorite_rpm.len()
            && self.manual_rpm.is_some() == profile.manual_rpm.is_some()
            && self.manual_rpm.is_none_or(|v| nonzero_sorted(&v))
            && nonzero_sorted(self.favorites())
            && nonzero_sorted(&self.auto_rpm)
            && self.sleep_rpm > 0
    }

    pub(crate) fn demand(&self, settings: Settings, band: Option<usize>) -> Option<Rpm> {
        let rpm = match settings.mode {
            Mode::Sleep => self.sleep_rpm,
            Mode::Auto => band
                .and_then(|i| self.auto_rpm.get(i))
                .copied()
                .unwrap_or(self.sleep_rpm),
            Mode::Favorite => *self.favorites().get(usize::from(settings.favorite_level))?,
            Mode::Manual => *self
                .manual_rpm?
                .get(usize::from(settings.fan_level.checked_sub(1)?))?,
        };
        Rpm::new(rpm)
    }
}

/// Distance below the first limit from which Auto goes down to its lowest step.
const FIRST_BELOW: u16 = 3;

/// Auto state is reset on power, mode and calibration changes.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AutoState {
    step: Option<usize>,
    since_ms: u64,
}

impl AutoState {
    pub const fn new() -> Self {
        Self {
            step: None,
            since_ms: 0,
        }
    }

    /// The step to run for this air.
    pub fn step(
        &mut self,
        profile: &SpeedProfile,
        now_ms: u64,
        sample: AirSample,
        frame_ms: Option<u64>,
    ) -> Option<usize> {
        let Some(mut band) = profile.band(sample) else {
            *self = Self::default();
            return None;
        };
        if sample.pm25.is_some_and(|pm| pm >= profile.top_from) {
            band = AUTO_STEPS - 1;
        }
        if profile.hold_ms > 0 {
            return Some(self.after_hold(frame_ms, band, profile.hold_ms));
        }
        let near = sample.pm25.is_some_and(|pm| profile.near_limit(pm));
        Some(self.follow(now_ms, band, near, profile.interval_ms, 1))
    }

    // A change is not a confirmation. Reversals can follow one frame apart
    // until another frame agrees with the current step.
    fn after_hold(&mut self, frame_ms: Option<u64>, band: usize, hold_ms: u64) -> usize {
        let current = self.step.unwrap_or(band);
        let Some(at) = frame_ms else { return current };
        if band == current {
            self.since_ms = at;
        } else if at.saturating_sub(self.since_ms) < hold_ms {
            return current;
        }
        self.step = Some(band);
        band
    }

    /// Go to the step of a band, near a limit one short of it.
    pub fn follow(
        &mut self,
        now_ms: u64,
        band: usize,
        near: bool,
        interval_ms: u64,
        first_band_above_clean: usize,
    ) -> usize {
        if let Some(step) = self.step
            && now_ms.saturating_sub(self.since_ms) < interval_ms
        {
            return step;
        }
        let previous = self.step.unwrap_or(0);
        let step = match band.cmp(&previous) {
            // The margin above clean air cannot select an intermediate
            // speed on the way up. The margin below retains any prior speed.
            Ordering::Greater if near && band == first_band_above_clean && previous == 0 => 0,
            Ordering::Less if near && band == 0 => previous,
            Ordering::Greater if near => band.saturating_sub(1),
            Ordering::Less if near => band.saturating_add(1),
            _ => band,
        };
        // A step short of the band is looked at again with the next reading.
        if step == band {
            self.since_ms = now_ms;
        }
        self.step = Some(step);
        step
    }
}
