//! The 4 Pro's main loop as the watchdog and the attempt record see it.
use app_purifier::Appliance;
use purifier_core::boot::HealthyGate;
use purifier_ports::start;

const SLICE_MS: u64 = 500;
/// Good running that clears the count of late stops.
const GOOD_MS: u64 = 600_000;
/// Without an answer from the host for this long a start counts as failed, so
/// that the loader, which the host can talk to, comes up in the end.
#[cfg(feature = "stock-loader")]
const HOST_ANSWER_MS: u64 = 60_000;

/// One step of the start is done. The watchdog runs since the reset and allows
/// 3 s for each.
pub(super) fn step() {
    start::feed_watchdog();
}

pub(super) struct Health {
    gate: HealthyGate,
    passes: u32,
    next: u64,
    supervised: bool,
    /// The application runs, since when.
    marked: Option<u64>,
    cleared: bool,
}

impl Health {
    pub(super) const fn new() -> Self {
        Self {
            gate: HealthyGate::new(0),
            passes: 0,
            next: SLICE_MS,
            supervised: false,
            marked: None,
            cleared: false,
        }
    }

    /// Once per pass of the main loop.
    pub(super) fn pass(&mut self, now: u64, app: &Appliance) {
        start::feed_watchdog();
        self.passes = self.passes.wrapping_add(1);
        if let Some(since) = self.marked {
            if !self.cleared && now.saturating_sub(since) >= GOOD_MS {
                start::forget_late_stops();
                self.cleared = true;
            }
            return;
        }
        if now < self.next {
            return;
        }
        self.next = now.saturating_add(SLICE_MS);
        self.supervised = self.supervised || self.gate.slice(self.passes);
        if self.supervised && self.host_answered(now, app) {
            start::mark_healthy();
            self.marked = Some(now);
        }
    }

    /// With the way back into the loader, an image that cannot talk to the
    /// host must not count as healthy: only the loader could replace it.
    #[cfg(feature = "stock-loader")]
    fn host_answered(&self, now: u64, app: &Appliance) -> bool {
        let answered = app.link.host_acknowledged();
        if !answered && now >= HOST_ANSWER_MS {
            start::fault(crate::note::NO_HOST);
        }
        answered
    }

    #[cfg(not(feature = "stock-loader"))]
    fn host_answered(&self, _now: u64, _app: &Appliance) -> bool {
        true
    }
}
