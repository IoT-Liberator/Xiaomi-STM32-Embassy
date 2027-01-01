//! Expiry of PM2.5 and climate data reported by the buffered runtime.
//! A board without a climate sensor has no climate deadline or silence fault.
//! `Fresh::current` compares the supplied timestamp to the current time.
//! The buffered OLED path can retain a reporting value during planned sensor
//! sleep and wake-up. `CurveRun::step_with_sources` in `curve_run.rs` checks
//! `Inputs::pm_held` to exclude that value from Auto's PM2.5 history.
use crate::Inputs;
use purifier_core::freshness::{PM_STALE_MS, TH_STALE_MS};
use purifier_core::{Fresh, Instant, Pm25Tracker};

pub(super) struct Sensors {
    tracker: Pm25Tracker,
    th_tracker: Option<Fresh<(i16, u16)>>,
}

pub(super) struct Readings {
    pub(super) pm: Option<u16>,
    pub(super) th: Option<(i16, u16)>,
    pub(super) pm_fault: bool,
    pub(super) th_fault: bool,
}

impl Sensors {
    pub(super) fn new(has_climate: bool) -> Self {
        Self {
            tracker: Pm25Tracker::new(PM_STALE_MS),
            th_tracker: has_climate.then(|| Fresh::new(TH_STALE_MS)),
        }
    }

    pub(super) fn deadline(&self, now: Instant, link_deadline_ms: u64) -> u64 {
        let stale = self.tracker.next_change(now).map(|t| t.as_millis());
        let th_stale = self
            .th_tracker
            .as_ref()
            .and_then(|tracker| tracker.next_change(now))
            .map(|t| t.as_millis());
        let stale = match (stale, th_stale) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        match stale {
            Some(at) => link_deadline_ms.min(at),
            None => link_deadline_ms,
        }
    }

    pub(super) fn silence(&self, now: Instant) -> (bool, bool) {
        (
            self.tracker.silent(now),
            self.th_tracker
                .as_ref()
                .is_some_and(|tracker| tracker.silent(now)),
        )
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
        if let (Some(tracker), Some((at_ms, value))) = (&mut self.th_tracker, climate) {
            tracker.update(Instant::from_millis(at_ms), value);
        }
        let now = Instant::from_millis(now_ms);
        let th = self.th_tracker.as_ref();
        let (pm_fault, th_fault) = self.silence(now);
        // The schedule may mask silence for the radio. Once the hold ends,
        // report freshness and silence immediately from the last real frame.
        let pm = if input.pm_held {
            reading.map(|(_, value)| value)
        } else {
            self.tracker.current(now)
        };

        Readings {
            pm,
            th: th.and_then(|tracker| tracker.current(now)),
            pm_fault,
            th_fault,
        }
    }
}
