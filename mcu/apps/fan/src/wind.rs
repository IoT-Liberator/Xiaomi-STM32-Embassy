//! Gear and percentage are two views of one speed. A gear selects a preset,
//! but writing a percentage keeps that exact value within its gear.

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
    // Legacy startup reports gear 0 and speed 1 until a level is selected.
    selected: Option<Speed>,
}

impl Wind {
    pub(super) const fn new(selected: Option<Speed>) -> Self {
        Self {
            mode: Mode::Straight,
            selected,
        }
    }

    pub(super) const fn active_speed(&self) -> Speed {
        match self.selected {
            Some(speed) => speed,
            None => Speed::Gear(1),
        }
    }

    pub(super) fn gear(&self) -> u8 {
        self.selected.map_or(0, Speed::gear)
    }

    pub(super) fn percent(&self) -> Option<u8> {
        self.active_speed().percent()
    }

    pub(super) fn select(&mut self, speed: Speed) {
        self.selected = Some(speed);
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
