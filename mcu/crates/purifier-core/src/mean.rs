//! One-minute mean of PM2.5 that feeds the Auto and Sleep curves (`docs/apps/purifier/auto-curve.md`).
//!
//! The control task ticks the ring once a second. Each tick adds one entry: the latest reading
//! if it is younger than [`ENTRY_MAX_AGE_MS`], otherwise a gap. A reading above [`VALID_MAX`]
//! (smoke saturating the sensor, which reports up to about 2300) counts as [`VALID_MAX`]. The mean
//! is valid while the ring holds at least [`MIN_VALID`] valid entries and the latest valid
//! reading is younger than [`MEAN_MAX_AGE_MS`]; it is reported in tenths of µg/m³.

/// Entries in the ring: one minute of one-second ticks.
pub const ENTRIES: usize = 60;
/// Valid entries needed for a valid mean.
pub const MIN_VALID: usize = 30;
/// Tick period in milliseconds.
pub const TICK_MS: u64 = 1_000;
/// A reading enters the ring only while it is younger than this.
pub const ENTRY_MAX_AGE_MS: u64 = 3_000;
/// The mean is invalid once the latest valid reading is this old.
pub const MEAN_MAX_AGE_MS: u64 = 5_000;
/// Largest reading in µg/m³ that the mean uses; a larger reading counts as this value.
pub const VALID_MAX: u16 = 1_000;

// A gap fits into each u16 slot because valid readings are bounded by VALID_MAX.
const GAP: u16 = u16::MAX;

/// Ring of one-second PM2.5 entries.
#[derive(Clone, Debug)]
pub struct Pm25Mean {
    ring: [u16; ENTRIES],
    /// Latest reading: time and value.
    latest: Option<(u64, u16)>,
    sum: u32,
    next: u8,
    valid: u8,
}

impl Default for Pm25Mean {
    fn default() -> Self {
        Self::new()
    }
}

impl Pm25Mean {
    /// Empty ring.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            ring: [GAP; ENTRIES],
            latest: None,
            sum: 0,
            next: 0,
            valid: 0,
        }
    }

    /// Record a sensor reading taken at `at_ms`. A reading above [`VALID_MAX`] counts as
    /// [`VALID_MAX`]: very high pollution must drive the fan up, not look like a silent sensor.
    pub fn reading(&mut self, at_ms: u64, pm25: u16) {
        self.latest = Some((at_ms, pm25.min(VALID_MAX)));
    }

    /// Add the entry of one tick at `now_ms`.
    pub fn tick(&mut self, now_ms: u64) {
        let entry = self
            .latest
            .filter(|&(at, _)| {
                now_ms
                    .checked_sub(at)
                    .is_some_and(|age| age < ENTRY_MAX_AGE_MS)
            })
            .map_or(GAP, |(_, value)| value);
        if let Some(slot) = self.ring.get_mut(usize::from(self.next)) {
            if *slot != GAP {
                self.valid = self.valid.saturating_sub(1);
                self.sum = self.sum.saturating_sub(u32::from(*slot));
            }
            if entry != GAP {
                self.valid = self.valid.saturating_add(1);
                self.sum = self.sum.saturating_add(u32::from(entry));
            }
            *slot = entry;
        }
        self.next = self.next.saturating_add(1);
        if usize::from(self.next) >= ENTRIES {
            self.next = 0;
        }
    }

    /// Entries in the ring that are no gap.
    #[must_use]
    pub fn valid_entries(&self) -> usize {
        usize::from(self.valid)
    }

    /// Whether the latest valid reading is younger than [`MEAN_MAX_AGE_MS`] at `now_ms`.
    #[must_use]
    pub fn sensor_alive(&self, now_ms: u64) -> bool {
        self.latest.is_some_and(|(at, _)| {
            now_ms
                .checked_sub(at)
                .is_some_and(|age| age < MEAN_MAX_AGE_MS)
        })
    }

    /// Latest valid reading at `now_ms`, while the sensor is alive.
    #[must_use]
    pub fn current(&self, now_ms: u64) -> Option<u16> {
        if !self.sensor_alive(now_ms) {
            return None;
        }
        self.latest.map(|(_, value)| value)
    }

    /// Mean in tenths of µg/m³ at `now_ms`, rounded half up, or `None` while the ring has
    /// fewer than [`MIN_VALID`] valid entries or the sensor is silent.
    #[must_use]
    pub fn mean_x10(&self, now_ms: u64) -> Option<u16> {
        if self.valid_entries() < MIN_VALID || !self.sensor_alive(now_ms) {
            return None;
        }
        let n = u32::from(self.valid);
        let x10 = self
            .sum
            .checked_mul(10)?
            .checked_add(n / 2)?
            .checked_div(n)?;
        u16::try_from(x10).ok()
    }
}
