//! Lifetimes of particle and climate measurements on all purifier boards.
//! For particles the clock starts with the last byte of a valid frame.
//! The OLED control cycle tracks PM2.5 and the index separately so a
//! planned radio hold cannot keep an Auto floor alive. Segment controllers
//! age both channels as one sample in `apps/purifier/src/polling/particles.rs`.
use crate::Instant;
use core::num::NonZeroU32;

/// A particle sample expires at this age, measured from frame completion.
pub const PM_STALE_MS: NonZeroU32 = NonZeroU32::new(5000).expect("positive particle lifetime");
/// Climate samples have their own validity interval, independent of the PM stream.
pub const TH_STALE_MS: NonZeroU32 = NonZeroU32::new(5000).expect("positive climate lifetime");

/// Latest reading of a sensor, with an age limit.
pub struct Fresh<T: Copy> {
    stale_after_ms: NonZeroU32,
    reading: Option<(Instant, T)>,
}
impl<T: Copy> Fresh<T> {
    /// Create an empty tracker.
    #[must_use]
    pub const fn new(stale_after_ms: NonZeroU32) -> Self {
        Self {
            stale_after_ms,
            reading: None,
        }
    }
    /// Clear a value that the latest frame explicitly reports as absent.
    pub fn clear(&mut self) {
        self.reading = None;
    }
    /// Replace the latest reading with its source timestamp.
    pub fn update(&mut self, at: Instant, value: T) {
        self.reading = Some((at, value));
    }
    /// Return the reading while its age is below the limit; backwards time has age zero.
    #[must_use]
    pub fn current(&self, now: Instant) -> Option<T> {
        self.current_sample(now).map(|(_, value)| value)
    }
    /// Preserve the source timestamp when handing a reading to a time-based average.
    #[must_use]
    pub fn current_sample(&self, now: Instant) -> Option<(Instant, T)> {
        self.reading
            .filter(|(at, _)| now.millis_since(*at) < u64::from(self.stale_after_ms.get()))
    }
    /// Whether the sensor has been silent for the stale limit.
    #[must_use]
    pub fn silent(&self, now: Instant) -> bool {
        self.current(now).is_none()
            && now.millis_since(self.reading.map_or(Instant::from_millis(0), |(at, _)| at))
                >= u64::from(self.stale_after_ms.get())
    }
    /// Next freshness or silence transition without a new reading.
    #[must_use]
    pub fn next_change(&self, now: Instant) -> Option<Instant> {
        if self.current(now).is_some() {
            // A saturated deadline that is not in the future would make the caller spin.
            self.stale_at()
                .filter(|at| at.as_millis() > now.as_millis())
        } else if self.reading.is_none() && !self.silent(now) {
            Some(Instant::from_millis(u64::from(self.stale_after_ms.get())))
        } else {
            None
        }
    }
    /// Saturating instant at which the reading becomes stale.
    #[must_use]
    pub fn stale_at(&self) -> Option<Instant> {
        self.reading.map(|(at, _)| {
            Instant::from_millis(
                at.as_millis()
                    .saturating_add(u64::from(self.stale_after_ms.get())),
            )
        })
    }
}

/// Freshness tracker for PM2.5.
pub type Pm25Tracker = Fresh<u16>;
