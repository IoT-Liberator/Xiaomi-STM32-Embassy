/// The Elite's motor has its supply this long before the clock.
const SUPPLY_LEAD_MS: u64 = 300;

/// Supply and release of the Elite's motor.
#[derive(Default)]
pub struct Supply {
    supplied: Option<u64>,
    /// A contact opened, and the motor has not run since.
    braked: bool,
}

impl Supply {
    /// What the outputs do for a motor that shall run or not, and whether the clock
    /// may run already.
    pub fn step(&mut self, now: u64, run: bool, open: bool) -> (bool, bool, bool) {
        if open {
            self.braked = true;
        } else if run {
            self.braked = false;
            self.supplied.get_or_insert(now);
        } else if !self.braked {
            self.supplied = None;
        }
        let ready = self
            .supplied
            .is_some_and(|at| now.saturating_sub(at) >= SUPPLY_LEAD_MS);
        (self.supplied.is_some(), !self.braked, ready)
    }
}
