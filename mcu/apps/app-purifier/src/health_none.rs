//! Boards without a record of failed starts and without a watchdog.
use app_purifier::Appliance;

pub(super) fn step() {}

pub(super) struct Health;

impl Health {
    pub(super) const fn new() -> Self {
        Self
    }
    pub(super) fn pass(&mut self, _now: u64, _app: &Appliance) {}
}
