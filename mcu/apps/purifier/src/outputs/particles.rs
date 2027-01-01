//! Particle sensor duty cycle and missing-frame detection.
use crate::model::SensorSchedule;
/// Longest time from waking the sensor to its first frame before silence is a
/// fault.
const SENSOR_FAULT_MS: u64 = 14_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sensor {
    Running { since: u64, until: Option<u64> },
    Sleeping { until: u64 },
}

/// The particle sensor runs with the unit. While the unit is off, or on with a
/// dark display, it wakes for a few seconds now and then.
pub(crate) struct SensorPower {
    schedule: SensorSchedule,
    state: Sensor,
    powered: bool,
    /// A frame came since the last wake.
    heard: bool,
    /// Wakes in a row that ended without one.
    silent: u8,
}

impl SensorPower {
    pub(crate) const fn new(schedule: SensorSchedule, now: u64) -> Self {
        let first = match schedule {
            SensorSchedule::Continuous => 0,
            SensorSchedule::Periodic { initial_ms } => initial_ms,
            SensorSchedule::WithPower { after_stop_ms } => after_stop_ms,
        };
        Self {
            schedule,
            state: Sensor::Running {
                since: now,
                until: Some(now.saturating_add(first as u64)),
            },
            powered: false,
            heard: false,
            silent: 0,
        }
    }

    /// A good frame.
    pub(crate) fn frame(&mut self) {
        self.heard = true;
        self.silent = 0;
    }

    /// Two wakes brought nothing: the last reading no longer stands.
    pub(crate) const fn dead(&self) -> bool {
        self.silent >= 2
    }

    /// Whether the sensor's line is high.
    pub(crate) fn step(&mut self, now: u64, power: bool, lit: bool) -> bool {
        if matches!(self.schedule, SensorSchedule::Continuous) {
            return true;
        }
        if let SensorSchedule::WithPower { after_stop_ms } = self.schedule {
            return self.with_power(now, power, u64::from(after_stop_ms));
        }
        let rises = power && !self.powered;
        self.powered = power;
        let ran = matches!(self.state, Sensor::Running { .. });
        self.state = match self.state {
            Sensor::Running { since, .. } if power && lit => Sensor::Running { since, until: None },
            Sensor::Sleeping { .. } if power && lit => Sensor::Running {
                since: now,
                until: None,
            },
            Sensor::Running { since, until: None } => Sensor::Running {
                since,
                until: Some(now.saturating_add(1000)),
            },
            Sensor::Running { until: Some(t), .. } if now >= t => Sensor::Sleeping {
                until: now.saturating_add(if power { 120_000 } else { 600_000 }),
            },
            Sensor::Sleeping { until } if now >= until || rises => Sensor::Running {
                since: now,
                until: Some(now.saturating_add(8000)),
            },
            state => state,
        };
        let runs = matches!(self.state, Sensor::Running { .. });
        if ran && !runs && !self.heard {
            self.silent = self.silent.saturating_add(1);
        }
        if runs && !ran {
            self.heard = false;
        }
        runs
    }

    /// Run while the appliance is on, plus any configured post-shutdown hold.
    fn with_power(&mut self, now: u64, power: bool, after_stop_ms: u64) -> bool {
        self.state = match self.state {
            Sensor::Sleeping { .. } if power => Sensor::Running {
                since: now,
                until: None,
            },
            Sensor::Running { since, .. } if power => Sensor::Running { since, until: None },
            Sensor::Running { since, until: None } if after_stop_ms > 0 => Sensor::Running {
                since,
                until: Some(now.saturating_add(after_stop_ms)),
            },
            Sensor::Running { until, .. } if until.is_none_or(|t| now >= t) => {
                Sensor::Sleeping { until: u64::MAX }
            }
            state => state,
        };
        matches!(self.state, Sensor::Running { .. })
    }

    /// Sleeping or waking can defer a silence fault, never the expiry of a measurement.
    pub(crate) fn fault(&self, silent: bool, now: u64) -> bool {
        silent && (self.awaited(now) || self.dead())
    }

    /// Frames are due. Before that the last reading stands.
    pub(crate) fn awaited(&self, now: u64) -> bool {
        matches!(self.schedule, SensorSchedule::Continuous)
            || matches!(self.state, Sensor::Running { since, .. } if now.saturating_sub(since) >= SENSOR_FAULT_MS)
    }
}
