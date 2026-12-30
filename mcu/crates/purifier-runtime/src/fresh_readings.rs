//! Expiry of PM2.5 and climate data reported by the OLED runtime.
//! `Appliance::stopped` in `apps/purifier/src/lib.rs` passes `PM_STALE_MS` and
//! `TH_STALE_MS` from `crates/purifier-core/src/freshness.rs` to `BufferedInputs::new`.
//! `Fresh::current` compares the supplied timestamp to the current time.
//! The buffered OLED path can retain a reporting value during planned sensor
//! sleep and wake-up. `CurveRun::step_with_sources` in `curve_run.rs` checks
//! `Inputs::pm_held` to exclude that value from Auto's PM2.5 history.
use crate::Inputs;
use core::num::NonZeroU32;
use purifier_core::{Fresh, Instant, Pm25Tracker};

pub(super) struct Sensors {
    tracker: Pm25Tracker,
    th_tracker: Fresh<(i16, u16)>,
}

pub(super) struct Readings {
    pub(super) pm: Option<u16>,
    pub(super) th: Option<(i16, u16)>,
    pub(super) pm_fault: bool,
    pub(super) th_fault: bool,
}

impl Sensors {
    pub(super) fn new(pm_stale_ms: NonZeroU32, th_stale_ms: NonZeroU32) -> Self {
        Self {
            tracker: Pm25Tracker::new(pm_stale_ms),
            th_tracker: Fresh::new(th_stale_ms),
        }
    }

    pub(super) fn deadline(&self, now: Instant, link_deadline_ms: u64) -> u64 {
        let stale = self.tracker.next_change(now).map(|t| t.as_millis());
        let th_stale = self.th_tracker.next_change(now).map(|t| t.as_millis());
        let stale = match (stale, th_stale) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        match stale {
            Some(at) => link_deadline_ms.min(at),
            None => link_deadline_ms,
        }
    }

    pub(super) fn update(&mut self, input: Inputs) -> Readings {
        let Inputs {
            now_ms,
            pm: reading,
            climate,
            ..
        } = input;
        if let Some((at_ms, value)) = reading.filter(|_| !input.pm_held) {
            self.tracker.update(Instant::from_millis(at_ms), value);
        }
        if let Some((at_ms, value)) = climate {
            self.th_tracker.update(Instant::from_millis(at_ms), value);
        }
        let th = self.th_tracker.current(Instant::from_millis(now_ms));
        // The schedule may mask silence for the radio. Once the hold ends,
        // report freshness and silence immediately from the last real frame.
        let pm = if input.pm_held {
            reading.map(|(_, value)| value)
        } else {
            self.tracker.current(Instant::from_millis(now_ms))
        };

        Readings {
            pm,
            th,
            pm_fault: self.tracker.silent(Instant::from_millis(now_ms)),
            th_fault: self.th_tracker.silent(Instant::from_millis(now_ms)),
        }
    }
}
