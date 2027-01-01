//! Evaluate CA4 requests against a single observation snapshot.
//!
//! The result is a simulation decision, without a motor port. Empty water
//! inhibits humidification. The exact stock hysteresis, drum sequence, drying
//! and cleaning transitions are unknown, so no timer or duty cycle is inferred.

use crate::{Demand, Humidifier};

/// Reason a simulated request is idle, or the requested mode if active.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    /// There is no power request.
    Off,
    /// The required measurements are not all valid.
    Unavailable,
    /// The supplied product fault takes precedence over climate regulation.
    Fault(u8),
    /// A valid measurement reported zero water.
    Empty,
    /// Automatic mode has reached its requested humidity.
    AtTarget,
    /// Conditions allow a simulated request. No physical output is enabled.
    Requested(Demand),
}

impl Humidifier {
    /// Evaluate the latest complete sample. Auto compares whole percent RH
    /// with the configured target. Manual levels do not require a humidity sample.
    pub fn decision(&self) -> Decision {
        let demand = self.demand();
        if demand == Demand::Off {
            return Decision::Off;
        }
        let sample = self.observations;
        match sample.fault_code {
            Some(0) => {}
            Some(fault @ 1..=15) => return Decision::Fault(fault),
            _ => return Decision::Unavailable,
        }
        match sample.water_level {
            Some(0) => return Decision::Empty,
            Some(level) if level <= self.product.limits.max_water_raw => {}
            _ => return Decision::Unavailable,
        }
        if let Demand::Automatic { target_percent } = demand {
            match sample.relative_humidity_percent {
                Some(rh @ 0..=100) if rh >= target_percent => return Decision::AtTarget,
                Some(0..=100) => {}
                _ => return Decision::Unavailable,
            }
        }
        Decision::Requested(demand)
    }
}
