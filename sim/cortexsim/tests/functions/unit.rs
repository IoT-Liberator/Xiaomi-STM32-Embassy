//! What more than one group of functions does with a unit.

use crate::harness::any_board::{MiioLink, Unit, both};

impl Unit {
    /// No coarse particles, on the boards that count them.
    pub(super) fn quiet_coarse(&mut self) {
        both!(self, b => b.pms.borrow_mut().words[0] = 1);
    }
    /// Whether the buzzer sounds within `ms`.
    pub(super) fn sounds(&mut self, ms: u64) -> bool {
        (0..ms / 20).any(|_| {
            self.run(20);
            both!(self, b => b.buzzer.borrow().toggling())
        })
    }
}
