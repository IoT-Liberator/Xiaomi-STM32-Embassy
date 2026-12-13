//! One-minute mean of PM2.5 that feeds the Auto and Sleep curves (curve specification §2).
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

/// Ring of one-second PM2.5 entries.
#[derive(Clone, Debug)]
pub struct Pm25Mean {
    ring: [Option<u16>; ENTRIES],
    /// Slot of the next entry.
    next: usize,
    /// Entries written so far, up to [`ENTRIES`].
    len: usize,
    valid: usize,
    sum: u32,
    /// Latest reading: time and value, valid or not.
    latest: Option<(u64, u16)>,
    /// Time of the latest valid reading.
    last_valid_at: Option<u64>,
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
            ring: [None; ENTRIES],
            next: 0,
            len: 0,
            valid: 0,
            sum: 0,
            latest: None,
            last_valid_at: None,
        }
    }

    /// Record a sensor reading taken at `at_ms`. A reading above [`VALID_MAX`] counts as
    /// [`VALID_MAX`]: very high pollution must drive the fan up, not look like a silent sensor.
    pub fn reading(&mut self, at_ms: u64, pm25: u16) {
        self.latest = Some((at_ms, pm25.min(VALID_MAX)));
        self.last_valid_at = Some(at_ms);
    }

    /// Add the entry of one tick at `now_ms`.
    pub fn tick(&mut self, now_ms: u64) {
        let entry = self
            .latest
            .filter(|&(at, value)| {
                value <= VALID_MAX && now_ms.saturating_sub(at) < ENTRY_MAX_AGE_MS
            })
            .map(|(_, value)| value);
        if let Some(slot) = self.ring.get_mut(self.next) {
            if self.len == ENTRIES {
                if let Some(old) = slot.take() {
                    self.valid = self.valid.saturating_sub(1);
                    self.sum = self.sum.saturating_sub(u32::from(old));
                }
            } else {
                self.len = self.len.saturating_add(1);
            }
            if let Some(value) = entry {
                self.valid = self.valid.saturating_add(1);
                self.sum = self.sum.saturating_add(u32::from(value));
            }
            *slot = entry;
        }
        self.next = self.next.saturating_add(1);
        if self.next >= ENTRIES {
            self.next = 0;
        }
    }

    /// Valid entries in the ring.
    #[must_use]
    pub const fn valid_entries(&self) -> usize {
        self.valid
    }

    /// Whether the latest valid reading is younger than [`MEAN_MAX_AGE_MS`] at `now_ms`.
    #[must_use]
    pub fn sensor_alive(&self, now_ms: u64) -> bool {
        self.last_valid_at
            .is_some_and(|at| now_ms.saturating_sub(at) < MEAN_MAX_AGE_MS)
    }

    /// Latest valid reading at `now_ms`, while the sensor is alive.
    #[must_use]
    pub fn current(&self, now_ms: u64) -> Option<u16> {
        if !self.sensor_alive(now_ms) {
            return None;
        }
        self.latest
            .filter(|&(_, value)| value <= VALID_MAX)
            .map(|(_, value)| value)
    }

    /// Mean in tenths of µg/m³ at `now_ms`, rounded half up, or `None` while the ring has
    /// fewer than [`MIN_VALID`] valid entries or the sensor is silent.
    #[must_use]
    pub fn mean_x10(&self, now_ms: u64) -> Option<u16> {
        if self.valid < MIN_VALID || !self.sensor_alive(now_ms) {
            return None;
        }
        let n = u32::try_from(self.valid).ok()?;
        let x10 = self
            .sum
            .checked_mul(10)?
            .checked_add(n / 2)?
            .checked_div(n)?;
        u16::try_from(x10).ok()
    }
}
