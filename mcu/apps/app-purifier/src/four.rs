//! What the models do beside the common control path: contacts that switch
//! the unit off, power of the particle sensor and of the motor, the filter tag,
//! the air-quality light and the tones.
use miio_device::profile::Tag;
use product_inputs::Model;
use purifier_core::{FilterLife, profile::SpeedProfile};
use purifier_profiles::tone::Tone;

/// Electrical outputs of one pass. Boards without them ignore these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outputs {
    /// The particle sensor may run. Low puts it to sleep.
    pub sensor: bool,
    /// Second motor output. Low after the upper lid has switched the unit off.
    pub rail: bool,
    /// Duty of the lights in percent, in the order of the board.
    pub lights: [u8; LAMPS],
    /// Bytes for the particle sensor.
    pub ask: Option<[u8; 4]>,
    /// The ionizer, on Elite its plasma stage.
    pub ionizer: bool,
    /// The Elite's motor may turn. Low from an open contact on.
    pub release: bool,
    /// UV lamp of the Elite.
    pub uv: bool,
    /// A tone that starts now.
    pub tone: Option<Tone>,
}

/// Longest time from waking the sensor to its first frame before silence is a
/// fault.
const SENSOR_FAULT_MS: u64 = 14_000;

/// The Smartmi keeps its sensor on for this long after the start and after the unit
/// went off.
const LAG_MS: u64 = 2000;

/// The Elite's motor has its supply this long before the clock.
const SUPPLY_LEAD_MS: u64 = 300;

/// Supply and release of the Elite's motor.
#[derive(Default)]
pub(crate) struct Motor {
    supplied: Option<u64>,
    /// A contact opened, and the motor has not run since.
    braked: bool,
}

impl Motor {
    /// What the outputs do for a motor that shall run or not, and whether the clock
    /// may run already.
    pub(crate) fn step(&mut self, now: u64, run: bool, open: bool) -> (bool, bool, bool) {
        if open {
            self.braked = true;
        } else if run {
            self.braked = false;
            self.supplied.get_or_insert(now);
        } else if !self.braked {
            self.supplied = None;
        }
        let ready = self
            .supplied
            .is_some_and(|at| now.saturating_sub(at) >= SUPPLY_LEAD_MS);
        (self.supplied.is_some(), !self.braked, ready)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sensor {
    Running { since: u64, until: Option<u64> },
    Sleeping { until: u64 },
}

/// The particle sensor runs with the unit. While the unit is off, or on with a
/// dark display, it wakes for a few seconds now and then.
pub(crate) struct SensorPower {
    model: Model,
    state: Sensor,
    powered: bool,
    /// A frame came since the last wake.
    heard: bool,
    /// Wakes in a row that ended without one.
    silent: u8,
}

impl SensorPower {
    pub(crate) const fn new(model: Model, now: u64) -> Self {
        let first = match model {
            Model::Mb5 | Model::Mb5a | Model::Vb4 => 4500,
            Model::Za1 => LAG_MS,
            Model::Meb1 | Model::Mb3 => 0,
        };
        Self {
            model,
            state: Sensor::Running {
                since: now,
                until: Some(now.saturating_add(first)),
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
        if matches!(self.model, Model::Meb1 | Model::Za1) {
            return self.with_power(now, power);
        }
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

    /// Elite and Smartmi: it runs while the unit is on, on Smartmi a little longer.
    fn with_power(&mut self, now: u64, power: bool) -> bool {
        let lag = if self.model == Model::Za1 { LAG_MS } else { 0 };
        self.state = match self.state {
            Sensor::Sleeping { .. } if power => Sensor::Running {
                since: now,
                until: None,
            },
            Sensor::Running { since, .. } if power => Sensor::Running { since, until: None },
            Sensor::Running { since, until: None } if lag > 0 => Sensor::Running {
                since,
                until: Some(now.saturating_add(lag)),
            },
            Sensor::Running { until, .. } if until.is_none_or(|t| now >= t) => {
                Sensor::Sleeping { until: u64::MAX }
            }
            state => state,
        };
        matches!(self.state, Sensor::Running { .. })
    }

    /// Frames are due. Before that the last reading stands.
    pub(crate) fn awaited(&self, now: u64) -> bool {
        matches!(self.state, Sensor::Running { since, .. } if now.saturating_sub(since) >= SENSOR_FAULT_MS)
    }
}

/// Hours a filter lasts at the lowest wear, and how the rest is rounded.
#[derive(Clone, Copy)]
pub(crate) struct Lifetime {
    pub(crate) hours: u32,
    /// The rest is rounded down, as on Smartmi. Elsewhere the worn part is.
    pub(crate) floor: bool,
}

impl Lifetime {
    pub(crate) const fn of(model: Model) -> Self {
        Self {
            hours: match model {
                Model::Meb1 => 8200,
                Model::Mb5 | Model::Mb5a | Model::Vb4 => 7000,
                Model::Za1 | Model::Mb3 => 3500,
            },
            floor: matches!(model, Model::Za1),
        }
    }
    fn percent(self, used: u32) -> u8 {
        let left = if self.floor {
            self.hours.saturating_sub(used).saturating_mul(100) / self.hours
        } else {
            100u32.saturating_sub(used.saturating_mul(100) / self.hours)
        };
        u8::try_from(left).unwrap_or(0)
    }
}
/// Time switched on between two updates of the tag.
const WRITE_EVERY_S: u16 = 300;

/// Identity and use of a tag as they were read.
type Uid = [u8; 7];

/// Use of the filter, kept on its tag. After a start or an open door the tag
/// counts, whatever it says. From then on this count does, and goes to the tag.
pub(crate) struct Filter {
    life: Lifetime,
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
    pub(crate) const fn new(life: Lifetime) -> Self {
        Self {
            life,
            uid: None,
            pages: None,
            half_s: 0,
            since_write: 0,
            missing: false,
            next_second: None,
        }
    }
    /// The host sets the used hours. The tag gets them with the next scan, which is
    /// due now.
    pub(crate) fn set_hours(&mut self, hours: u16) {
        if self.uid.is_some() {
            self.half_s = u64::from(hours).saturating_mul(7200);
            self.since_write = WRITE_EVERY_S;
        }
    }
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
        Some(FilterLife {
            life_pct: self.life.percent(self.hours()),
            used_hours: u16::try_from(self.hours()).unwrap_or(u16::MAX),
        })
    }
    pub(crate) fn days_left(&self) -> Option<u16> {
        self.uid?;
        u16::try_from(self.life.hours.saturating_sub(self.hours()) / 24).ok()
    }
}

/// What the 4, 4 Pro and Smartmi count in their EEPROM every five minutes switched
/// on. The words of a new memory read as -1, and the originals count on from there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Cleaned air in m³.
    pub volume: u32,
    /// Sum of the PM2.5 samples, and their number.
    pub pm25_sum: u32,
    /// See `pm25_sum`.
    pub samples: u32,
    /// Seconds switched on. Only the Smartmi stores them.
    pub running_s: u32,
}

impl Stats {
    /// Mean of the samples, 0 without any.
    #[must_use]
    pub const fn mean(self) -> u32 {
        match self.pm25_sum.checked_div(self.samples) {
            Some(mean) => mean,
            None => 0,
        }
    }
}

/// Counts the seconds between two entries.
#[derive(Default)]
pub(crate) struct Account {
    pub(crate) stats: Option<Stats>,
    seconds: u16,
}

impl Account {
    /// Seconds switched on, with those that are not stored yet.
    pub(crate) fn running_s(&self) -> Option<u32> {
        self.stats
            .map(|s| s.running_s.wrapping_add(self.seconds.into()))
    }

    /// A second switched on.
    pub(crate) fn second(&mut self, profile: &SpeedProfile, rpm: u16, pm25: Option<u16>) {
        self.seconds = self.seconds.saturating_add(1);
        if self.seconds < WRITE_EVERY_S {
            return;
        }
        self.seconds = 0;
        if let Some(stats) = &mut self.stats {
            stats.running_s = stats.running_s.wrapping_add(WRITE_EVERY_S.into());
            let volume = profile.volume_at(WRITE_EVERY_S.into(), rpm);
            stats.volume = stats.volume.wrapping_add(volume);
            stats.pm25_sum = stats.pm25_sum.wrapping_add(pm25.unwrap_or(0).into());
            stats.samples = stats.samples.wrapping_add(1);
        }
    }
}

/// Channels of the lights of a board, at most.
pub const LAMPS: usize = 5;

/// Duty in percent of green and red on 4 and 4 Pro by air band, dim and bright.
const FOUR_LIGHT: [[[u8; 2]; 6]; 2] = [
    [[3, 0], [2, 3], [1, 4], [0, 3], [0, 3], [0, 3]],
    [[4, 0], [6, 9], [1, 9], [0, 7], [0, 7], [0, 7]],
];
/// The three colours of the Elite by air band when bright. Dim is a fifth.
const ELITE_LIGHT: [[u8; 3]; 6] = [
    [0, 0, 70],
    [100, 50, 40],
    [100, 15, 5],
    [0, 100, 0],
    [0, 100, 0],
    [0, 100, 0],
];

/// The lights beside the display: the colour of the air, and on Elite and Smartmi the
/// keys. `on`: the unit runs and has no motor fault. `band`: the one the host reads.
pub(crate) fn lights(model: Model, on: bool, brightness: u8, band: Option<u8>) -> [u8; LAMPS] {
    let level = brightness.min(2);
    let band = band.filter(|_| on && level > 0).map(usize::from);
    match model {
        Model::Mb5 | Model::Mb5a | Model::Vb4 => {
            let [green, red] = band
                .and_then(|band| {
                    let row = FOUR_LIGHT.get(usize::from(level.checked_sub(1)?))?;
                    row.get(band).copied()
                })
                .unwrap_or_default();
            [green, red, 0, 0, 0]
        }
        Model::Meb1 => {
            let colour = band.and_then(|band| ELITE_LIGHT.get(band));
            let [a, b, c] = colour
                .copied()
                .unwrap_or_default()
                .map(|v| if level == 1 { v / 5 } else { v });
            // Switched off, one key shows where the unit goes on.
            let keys = if on && level == 2 { 100 } else { 10 };
            [a, b, c, if on { keys } else { 0 }, keys]
        }
        Model::Mb3 => [0; LAMPS],
        Model::Za1 => {
            let duty = if level == 1 { 15 } else { 30 };
            let mut lamps = [0; LAMPS];
            if let Some(lamp) = band.and_then(|band| lamps.get_mut(band / 2)) {
                *lamp = duty;
            }
            let [a, b, c, ..] = lamps;
            let keys = match level {
                2 if on => 70,
                1 if on => 50,
                _ => 10,
            };
            [a, b, c, keys, 0]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sensor_follows_the_unit_and_wakes_now_and_then() {
        let mut s = SensorPower::new(Model::Vb4, 500);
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
        let mut s = SensorPower::new(Model::Vb4, 0);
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
        let mut f = Filter::new(Lifetime::of(Model::Vb4));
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
            let mut f = Filter::new(Lifetime::of(Model::Vb4));
            f.read([1; 7], hours * 3600);
            let life = f.life().unwrap();
            assert_eq!(
                (life.life_pct, u32::from(life.used_hours), f.days_left()),
                (pct, hours, Some(days))
            );
        }
    }

    #[test]
    fn the_lights_need_power_brightness_and_a_reading() {
        use Model::{Mb5, Meb1, Vb4, Za1};
        for (model, band, bright, dim) in [
            (Mb5, 1, [6, 9, 0, 0, 0], [2, 3, 0, 0, 0]),
            (Vb4, 5, [0, 7, 0, 0, 0], [0, 3, 0, 0, 0]),
            (Meb1, 0, [0, 0, 70, 100, 100], [0, 0, 14, 10, 10]),
            (Meb1, 1, [100, 50, 40, 100, 100], [20, 10, 8, 10, 10]),
            (Meb1, 2, [100, 15, 5, 100, 100], [20, 3, 1, 10, 10]),
            (Meb1, 4, [0, 100, 0, 100, 100], [0, 20, 0, 10, 10]),
            (Za1, 1, [30, 0, 0, 70, 0], [15, 0, 0, 50, 0]),
            (Za1, 2, [0, 30, 0, 70, 0], [0, 15, 0, 50, 0]),
            (Za1, 5, [0, 0, 30, 70, 0], [0, 0, 15, 50, 0]),
        ] {
            assert_eq!(lights(model, true, 2, Some(band)), bright, "{model:?}");
            assert_eq!(lights(model, true, 1, Some(band)), dim, "{model:?}");
        }
        // Display dark, no reading, off: at most the keys glow.
        for (model, dark, none, off) in [
            (Vb4, [0; 5], [0; 5], [0; 5]),
            (
                Meb1,
                [0, 0, 0, 10, 10],
                [0, 0, 0, 100, 100],
                [0, 0, 0, 0, 10],
            ),
            (Za1, [0, 0, 0, 10, 0], [0, 0, 0, 70, 0], [0, 0, 0, 10, 0]),
        ] {
            assert_eq!(lights(model, true, 0, Some(1)), dark);
            assert_eq!(lights(model, true, 2, None), none);
            assert_eq!(lights(model, false, 2, Some(1)), off);
        }
    }

    #[test]
    fn each_model_rounds_the_rest_of_its_filter_as_its_original() {
        for (model, used, percent) in [
            (Model::Meb1, 1000, 88),
            (Model::Meb1, 8000, 3),
            (Model::Vb4, 1000, 86),
            (Model::Mb5, 10, 100),
            (Model::Za1, 10, 99),
            (Model::Za1, 4000, 0),
        ] {
            assert_eq!(Lifetime::of(model).percent(used), percent, "{model:?}");
        }
    }

    #[test]
    fn the_host_sets_the_hours_of_a_known_tag() {
        let mut f = Filter::new(Lifetime::of(Model::Vb4));
        f.set_hours(5);
        assert!(!f.write_due());
        f.read([1; 7], 3600);
        f.set_hours(5);
        assert!(f.write_due() && f.read([1; 7], 3600));
        assert_eq!(f.use_s(), 18_000);
    }

    #[test]
    fn the_account_counts_on_from_an_empty_memory() {
        let mut a = Account {
            stats: Some(Stats {
                volume: u32::MAX,
                pm25_sum: u32::MAX,
                samples: u32::MAX,
                running_s: 100,
            }),
            seconds: 0,
        };
        for _ in 0..300 {
            a.second(&purifier_profiles::VB4, 1650, Some(12));
        }
        let first = a.stats.unwrap();
        assert_eq!((first.volume, first.pm25_sum, first.samples), (40, 11, 0));
        assert_eq!(first.mean(), 0);
        for _ in 0..300 {
            a.second(&purifier_profiles::VB4, 860, Some(200));
        }
        let second = a.stats.unwrap();
        assert_eq!((second.volume, second.mean()), (61, 211));
        a.second(&purifier_profiles::VB4, 860, None);
        assert_eq!((second.running_s, a.running_s()), (700, Some(701)));
    }

    #[test]
    fn elite_and_smartmi_run_their_sensor_with_the_unit() {
        let mut elite = SensorPower::new(Model::Meb1, 0);
        assert!(!elite.step(0, false, true));
        assert!(elite.step(10, true, false));
        assert!(!elite.awaited(14_009) && elite.awaited(14_010));
        assert!(!elite.step(20_000, false, true) && !elite.awaited(60_000));
        let mut smartmi = SensorPower::new(Model::Za1, 0);
        assert!(smartmi.step(1990, false, true) && !smartmi.step(2000, false, true));
        assert!(smartmi.step(5000, true, true) && smartmi.step(6000, false, true));
        assert!(smartmi.step(7990, false, true) && !smartmi.step(8000, false, true));
        assert!(!smartmi.step(2_000_000, false, true));
    }

    #[test]
    fn the_elites_motor_has_its_supply_before_the_clock() {
        let mut m = Motor::default();
        assert_eq!(m.step(0, false, false), (false, true, false));
        assert_eq!(m.step(10, true, false), (true, true, false));
        assert_eq!(m.step(310, true, false), (true, true, true));
        // An open contact takes the release, not the supply.
        assert_eq!(m.step(400, false, true), (true, false, true));
        assert_eq!(m.step(500, false, false), (true, false, true));
        assert_eq!(m.step(600, true, false), (true, true, true));
        assert_eq!(m.step(700, false, false), (false, true, false));
    }
}
