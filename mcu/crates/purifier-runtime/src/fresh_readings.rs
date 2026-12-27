//! The last PM2.5 and climate readings, which expire when their sensor falls silent.
//! Appliance::new in apps/purifier/src/lib.rs passes PM_STALE_MS and TH_STALE_MS
//! from crates/purifier-core/src/air.rs to Cycle::new. Fresh::current there
//! checks the sample timestamp, so a delayed consumer cannot extend its life.
use crate::Inputs;
use core::num::NonZeroU32;
use purifier_core::{Instant, Pm25Tracker, air::Fresh};

pub(super) struct Sensors {
    tracker: Pm25Tracker,
    th_tracker: Fresh<(i16, u16)>,
    last: Option<u16>,
    th_last: Option<(i16, u16)>,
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
            last: None,
            th_last: None,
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
        if let Some((at_ms, value)) = reading {
            self.tracker.update(Instant::from_millis(at_ms), value);
            self.last = Some(value);
        }
        if let Some((at_ms, value)) = climate {
            self.th_tracker.update(Instant::from_millis(at_ms), value);
            self.th_last = Some(value);
        }
        let th = self.th_tracker.current(Instant::from_millis(now_ms));
        let pm = self.tracker.current(Instant::from_millis(now_ms));

        Readings {
            pm,
            th,
            pm_fault: self.tracker.silent(Instant::from_millis(now_ms)),
            th_fault: self.th_tracker.silent(Instant::from_millis(now_ms)),
        }
    }
}
