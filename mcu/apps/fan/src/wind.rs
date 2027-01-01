//! Gear and percentage are two views of one speed. A gear selects a preset,
//! but writing a percentage keeps that exact value within its gear.

use crate::products::wind::Gear;

/// Airflow pattern requested by the user.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    /// Straight wind.
    Straight,
    /// Natural wind.
    Natural,
}

/// The form of the most recent speed request for the selected mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Speed {
    /// One-based preset number.
    Gear(u8),
    /// Stepless speed, 1 through 100 percent.
    Percent(u8),
}

#[derive(Clone)]
pub(super) struct Wind {
    pub(super) mode: Mode,
    speed: Speed,
    // The percentage can be available while the reported gear remains
    // zero until the first speed selection.
    gear_visible: bool,
}

impl Wind {
    pub(super) const fn at_boot(mode: Mode, speed: Speed, gear_visible: bool) -> Self {
        Self {
            mode,
            speed,
            gear_visible,
        }
    }

    pub(super) const fn active_speed(&self) -> Speed {
        self.speed
    }

    pub(super) fn gear(&self, gears: &[Gear]) -> u8 {
        if !self.gear_visible {
            return 0;
        }
        match self.speed {
            Speed::Gear(n) => n,
            Speed::Percent(percent) => {
                let below = gears.partition_point(|gear| gear.upper_percent < percent);
                below as u8 + 1
            }
        }
    }

    pub(super) fn percent(&self, gears: &[Gear]) -> Option<u8> {
        match self.speed {
            Speed::Gear(n) => gears
                .get(usize::from(n.checked_sub(1)?))
                .map(|gear| gear.preset_percent),
            Speed::Percent(percent) => Some(percent),
        }
    }

    pub(super) fn select(&mut self, speed: Speed) {
        self.speed = speed;
        self.gear_visible = true;
    }

    pub(super) fn set_natural_percent(&mut self, percent: u8) {
        if percent == 0 {
            self.mode = Mode::Straight;
        } else {
            self.mode = Mode::Natural;
            self.select(Speed::Percent(percent));
        }
    }
}
