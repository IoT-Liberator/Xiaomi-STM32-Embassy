//! What the 4 and 4 Pro do beside the common control path: contacts that switch
//! the unit off, power of the particle sensor and of the motor, the filter tag,
//! the air-quality light and the tones.
use miio_device::profile::Tag;
use purifier_core::FilterLife;
use purifier_profiles::tone::Tone;

/// Electrical outputs of one pass. Boards without them ignore these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outputs {
    /// The particle sensor may run. Low puts it to sleep.
    pub sensor: bool,
    /// Second motor output. Low after the upper lid has switched the unit off.
    pub rail: bool,
    /// Duty of the green and of the red light, percent.
    pub light: (u8, u8),
    /// Bytes for the particle sensor.
    pub ask: Option<[u8; 4]>,
    /// A tone that starts now.
    pub tone: Option<Tone>,
}

/// Longest time from waking the sensor to its first frame before silence is a
/// fault.
const SENSOR_FAULT_MS: u64 = 14_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sensor {
    Running { since: u64, until: Option<u64> },
    Sleeping { until: u64 },
}

/// The particle sensor runs with the unit. While the unit is off, or on with a
/// dark display, it wakes for a few seconds now and then.
pub(crate) struct SensorPower {
    state: Sensor,
    powered: bool,
    /// A frame came since the last wake.
    heard: bool,
    /// Wakes in a row that ended without one.
    silent: u8,
}

impl SensorPower {
    pub(crate) const fn new(now: u64) -> Self {
        Self {
            state: Sensor::Running {
                since: now,
                until: Some(now.saturating_add(4500)),
            },
            powered: false,
            heard: false,
            silent: 0,
        }
    }

    /// A good frame.
    pub(crate) fn frame(&mut self) {
        self.heard = true;
        self.silent = 0;
    }

    /// Two wakes brought nothing: the last reading no longer stands.
    pub(crate) const fn dead(&self) -> bool {
        self.silent >= 2
    }

    /// Whether the sensor's line is high.
    pub(crate) fn step(&mut self, now: u64, power: bool, lit: bool) -> bool {
        let rises = power && !self.powered;
        self.powered = power;
        let ran = matches!(self.state, Sensor::Running { .. });
        self.state = match self.state {
            Sensor::Running { since, .. } if power && lit => Sensor::Running { since, until: None },
            Sensor::Sleeping { .. } if power && lit => Sensor::Running {
                since: now,
                until: None,
            },
            Sensor::Running { since, until: None } => Sensor::Running {
                since,
                until: Some(now.saturating_add(1000)),
            },
            Sensor::Running { until: Some(t), .. } if now >= t => Sensor::Sleeping {
                until: now.saturating_add(if power { 120_000 } else { 600_000 }),
            },
            Sensor::Sleeping { until } if now >= until || rises => Sensor::Running {
                since: now,
                until: Some(now.saturating_add(8000)),
            },
            state => state,
        };
        let runs = matches!(self.state, Sensor::Running { .. });
        if ran && !runs && !self.heard {
            self.silent = self.silent.saturating_add(1);
        }
        if runs && !ran {
            self.heard = false;
        }
        runs
    }

    /// Frames are due. Before that the last reading stands.
    pub(crate) fn awaited(&self, now: u64) -> bool {
        matches!(self.state, Sensor::Running { since, .. } if now.saturating_sub(since) >= SENSOR_FAULT_MS)
    }
}

/// Hours a filter lasts at the lowest wear.
const LIFE_HOURS: u32 = 7000;
/// Time switched on between two updates of the tag.
const WRITE_EVERY_S: u16 = 300;

/// Identity and use of a tag as they were read.
type Uid = [u8; 7];

/// Use of the filter, kept on its tag. After a start or an open door the tag
/// counts, whatever it says. From then on this count does, and goes to the tag.
#[derive(Default)]
pub(crate) struct Filter {
    uid: Option<Uid>,
    /// Pages 4 to 7 of that tag.
    pages: Option<[u8; 16]>,
    /// Weighted use in half seconds.
    half_s: u64,
    since_write: u16,
    /// The scan at the start or after a door gave no readable tag.
    missing: bool,
    next_second: Option<u64>,
}

impl Filter {
    pub(crate) const fn known(&self) -> bool {
        self.uid.is_some()
    }
    pub(crate) const fn missing(&self) -> bool {
        self.missing
    }
    /// A door was open: the filter may be another one.
    pub(crate) fn forget(&mut self) {
        self.uid = None;
        self.pages = None;
        self.missing = false;
    }
    pub(crate) fn lost(&mut self) {
        self.uid = None;
        self.pages = None;
        self.missing = true;
    }
    /// A tag was read. True: its use is to be written.
    pub(crate) fn read(&mut self, uid: Uid, use_s: u32) -> bool {
        self.missing = false;
        if self.uid == Some(uid) {
            return self.write_due() && self.use_s() != use_s;
        }
        self.uid = Some(uid);
        self.pages = None;
        self.half_s = u64::from(use_s).saturating_mul(2);
        self.since_write = 0;
        false
    }
    /// Pages 4 to 7 of the known tag.
    pub(crate) fn describe(&mut self, pages: [u8; 16]) {
        self.pages = Some(pages);
    }
    pub(crate) fn tag(&self) -> Option<Tag> {
        self.uid.map(|uid| Tag {
            uid,
            pages: self.pages,
        })
    }
    /// The value on the tag was confirmed, or writing it failed: the next try
    /// is due after the usual time.
    pub(crate) fn written(&mut self) {
        self.since_write = 0;
    }
    pub(crate) const fn write_due(&self) -> bool {
        self.uid.is_some() && self.since_write >= WRITE_EVERY_S
    }
    pub(crate) fn use_s(&self) -> u32 {
        u32::try_from(self.half_s / 2).unwrap_or(u32::MAX)
    }
    /// The unit is on. Bad air wears the filter faster.
    pub(crate) fn step(&mut self, now: u64, on: bool, band: u8) {
        if !on {
            self.next_second = None;
            return;
        }
        let next = self.next_second.get_or_insert(now.saturating_add(1000));
        if now < *next {
            return;
        }
        *next = next.saturating_add(1000).max(now);
        if self.uid.is_some() {
            self.half_s = self.half_s.saturating_add(match band {
                0..=2 => 2,
                3..=4 => 3,
                _ => 4,
            });
            self.since_write = self.since_write.saturating_add(1);
        }
    }
    fn hours(&self) -> u32 {
        self.use_s() / 3600
    }
    pub(crate) fn life(&self) -> Option<FilterLife> {
        self.uid?;
        let worn = self.hours().saturating_mul(100) / LIFE_HOURS;
        Some(FilterLife {
            life_pct: u8::try_from(100u32.saturating_sub(worn)).unwrap_or(0),
            used_hours: u16::try_from(self.hours()).unwrap_or(u16::MAX),
        })
    }
    pub(crate) fn days_left(&self) -> Option<u16> {
        self.uid?;
        u16::try_from(LIFE_HOURS.saturating_sub(self.hours()) / 24).ok()
    }
}

/// Duty of the green and the red light for a band of air quality at full and at
/// reduced brightness.
const LIGHT: [[(u8, u8); 6]; 2] = [
    [(3, 0), (2, 3), (1, 4), (0, 3), (0, 3), (0, 3)],
    [(4, 0), (6, 9), (1, 9), (0, 7), (0, 7), (0, 7)],
];

pub(crate) fn light(power: bool, brightness: u8, band: Option<u8>) -> (u8, u8) {
    let Some(band) = band.filter(|_| power) else {
        return (0, 0);
    };
    usize::from(brightness)
        .checked_sub(1)
        .and_then(|row| LIGHT.get(row)?.get(usize::from(band)))
        .copied()
        .unwrap_or((0, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sensor_follows_the_unit_and_wakes_now_and_then() {
        let mut s = SensorPower::new(500);
        assert!(s.step(4999, false, true));
        assert!(!s.step(5000, false, true));
        assert!(!s.step(604_999, false, true));
        assert!(s.step(605_000, false, true));
        assert!(s.step(612_999, false, true));
        assert!(!s.step(613_000, false, true));
        // On: at once, and for as long as the display is lit.
        assert!(s.step(700_000, true, true));
        assert!(s.step(9_000_000, true, true));
        assert!(s.awaited(714_000) && !s.awaited(713_999));
        // Dark: two minutes asleep, eight seconds awake.
        assert!(s.step(9_000_001, true, false));
        assert!(!s.step(9_001_001, true, false));
        assert!(!s.step(9_121_000, true, false));
        assert!(s.step(9_121_001, true, false));
        // Off again.
        assert!(!s.step(9_129_001, false, true));
        assert!(!s.awaited(u64::MAX));
        assert!(s.step(9_130_000, true, false), "power on wakes it");
    }

    #[test]
    fn two_silent_wakes_mark_the_sensor_dead_and_a_frame_clears_it() {
        let mut s = SensorPower::new(0);
        s.step(0, true, true);
        s.frame();
        // Dark from here on: asleep after a second, awake 8 s in 128.
        let mut now = 1000;
        let mut wake = |s: &mut SensorPower, frame: bool| {
            while s.step(now, true, false) {
                now += 100;
            }
            while !s.step(now, true, false) {
                now += 100;
            }
            if frame {
                s.frame();
            }
        };
        wake(&mut s, true);
        wake(&mut s, false);
        assert!(!s.dead());
        wake(&mut s, false);
        assert!(!s.dead(), "one silent wake");
        wake(&mut s, false);
        assert!(s.dead());
        s.frame();
        assert!(!s.dead());
    }

    #[test]
    fn the_filter_wears_by_time_and_air_and_the_tag_wins() {
        let mut f = Filter::default();
        assert_eq!(f.life(), None);
        assert!(!f.read([1; 7], 3600));
        for s in 0..=300 {
            f.step(s * 1000, true, 0);
        }
        assert_eq!(f.use_s(), 3900);
        assert!(f.write_due());
        assert!(f.read([1; 7], 3600), "the tag is behind");
        f.written();
        assert!(!f.write_due());
        // 1.5 and 2 in worse air, nothing while off.
        for s in 301..=310 {
            f.step(s * 1000, true, if s <= 305 { 3 } else { 5 });
        }
        assert_eq!(f.use_s(), 3900 + 17);
        f.step(400_000, false, 5);
        f.step(400_500, true, 5);
        assert_eq!(f.use_s(), 3917);
        // A page gone wrong is not taken over.
        assert!(!f.read([1; 7], u32::MAX));
        assert_eq!(f.use_s(), 3917);
        // After a door what the tag says counts, for any tag.
        f.forget();
        assert_eq!(f.life(), None);
        assert!(!f.read([1; 7], 10));
        assert_eq!(f.use_s(), 10);
        assert!(!f.read([2; 7], 7));
        assert_eq!(f.use_s(), 7);
    }

    #[test]
    fn life_is_a_share_of_7000_hours() {
        for (hours, pct, days) in [
            (0, 100, 291),
            (69, 100, 288),
            (70, 99, 288),
            (3500, 50, 145),
            (6999, 1, 0),
            (7000, 0, 0),
            (9000, 0, 0),
        ] {
            let mut f = Filter::default();
            f.read([1; 7], hours * 3600);
            let life = f.life().unwrap();
            assert_eq!(
                (life.life_pct, u32::from(life.used_hours), f.days_left()),
                (pct, hours, Some(days))
            );
        }
    }

    #[test]
    fn the_light_needs_power_brightness_and_a_reading() {
        assert_eq!(light(true, 2, Some(1)), (6, 9));
        assert_eq!(light(true, 1, Some(5)), (0, 3));
        for dark in [
            light(false, 2, Some(1)),
            light(true, 0, Some(1)),
            light(true, 2, None),
        ] {
            assert_eq!(dark, (0, 0));
        }
    }
}
