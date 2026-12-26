//! Fail-closed, sampled door input qualification.
use crate::supervisor::{Door, Instant};
use core::num::NonZeroU32;

/// Qualifies closed samples; an open sample is reported immediately.
///
/// This filter alone can miss an opening between samples. The board also
/// latches contact edges in `drivers/contacts/interrupts.rs`. The first
/// closed sample never reports [`Door::Closed`].
#[derive(Debug)]
pub struct DoorFilter {
    stable_ms: NonZeroU32,
    max_gap_ms: NonZeroU32,
    closed_since: Option<Instant>,
    last_sample: Option<Instant>,
}

impl DoorFilter {
    /// Require closed samples spanning `close_stable_ms`, with no gap larger
    /// than `max_sample_gap_ms`. A backwards timestamp restarts qualification.
    #[must_use]
    pub const fn new(close_stable_ms: NonZeroU32, max_sample_gap_ms: NonZeroU32) -> Self {
        Self {
            stable_ms: close_stable_ms,
            max_gap_ms: max_sample_gap_ms,
            closed_since: None,
            last_sample: None,
        }
    }

    /// Sample the input, immediately reporting an open reading.
    pub fn sample(&mut self, now: Instant, reads_open: bool) -> Door {
        if self.last_sample.is_some_and(|last| {
            now < last || now.millis_since(last) > u64::from(self.max_gap_ms.get())
        }) {
            self.closed_since = None;
        }
        self.last_sample = Some(now);
        if reads_open {
            self.closed_since = None;
            return Door::Open;
        }
        let since = *self.closed_since.get_or_insert(now);
        if now.millis_since(since) >= u64::from(self.stable_ms.get()) {
            Door::Closed
        } else {
            Door::Unknown
        }
    }
}
