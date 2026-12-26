//! Gear and percentage are two views of one speed. A gear selects a preset,
//! but writing a percentage keeps that exact value within its gear.

use smartmi_link::Dialect;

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
    /// Discrete gear, 1 through 4.
    Gear(u8),
    /// Stepless speed, 1 through 100 percent.
    Percent(u8),
}

impl Speed {
    // Measured at each transition in both UART dialects. The inverse mapping
    // selects one specific preset within each range.
    fn gear(self) -> u8 {
        match self {
            Self::Gear(n) => n,
            Self::Percent(1..=27) => 1,
            Self::Percent(28..=54) => 2,
            Self::Percent(55..=80) => 3,
            Self::Percent(_) => 4,
        }
    }

    fn percent(self) -> Option<u8> {
        match self {
            Self::Gear(1) => Some(1),
            Self::Gear(2) => Some(35),
            Self::Gear(3) => Some(74),
            Self::Gear(4) => Some(100),
            Self::Gear(_) => None,
            Self::Percent(n) => Some(n),
        }
    }
}

#[derive(Clone)]
pub(super) struct Wind {
    pub(super) mode: Mode,
    speed: Speed,
    // At a legacy cold start, speed_level already has its stored percentage
    // while fan_level remains zero until the first speed selection.
    gear_visible: bool,
}

impl Wind {
    pub(super) const fn at_boot(mode: Mode, speed: Speed, dialect: Dialect) -> Self {
        Self {
            mode,
            speed,
            gear_visible: matches!(dialect, Dialect::Numeric),
        }
    }

    pub(super) const fn active_speed(&self) -> Speed {
        self.speed
    }

    pub(super) fn gear(&self) -> u8 {
        if self.gear_visible {
            self.speed.gear()
        } else {
            0
        }
    }

    pub(super) fn percent(&self) -> Option<u8> {
        self.active_speed().percent()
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
