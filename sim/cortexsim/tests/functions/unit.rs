//! What more than one group of functions does with a unit.

use crate::harness::unit::{MiioLink, Unit, both};

impl Unit {
    /// Whether the buzzer sounds within `ms`.
    pub(super) fn sounds(&mut self, ms: u64) -> bool {
        (0..ms / 20).any(|_| {
            self.run(20);
            both!(self, b => b.buzzer.borrow().toggling())
        })
    }
}
