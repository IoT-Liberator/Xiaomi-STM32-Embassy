//! Discrete and stepless requests share the same wind mode state.

use smartmi_link::{Value, code};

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
    pub(super) fn gear(self) -> Result<Value, i32> {
        match self {
            Self::Gear(n) => Ok(Value::Int(n.into())),
            Self::Percent(_) => Err(code::FAILED),
        }
    }

    pub(super) fn percent(self) -> Result<Value, i32> {
        match self {
            Self::Percent(n) => Ok(Value::Int(n.into())),
            Self::Gear(_) => Err(code::FAILED),
        }
    }
}

#[derive(Clone)]
pub(super) struct Wind {
    straight: Speed,
    natural: Option<Speed>,
}

impl Wind {
    pub(super) const fn new() -> Self {
        Self {
            straight: Speed::Gear(1),
            natural: None,
        }
    }

    pub(super) const fn mode(&self) -> Mode {
        if self.natural.is_some() {
            Mode::Natural
        } else {
            Mode::Straight
        }
    }

    pub(super) const fn active_speed(&self) -> Speed {
        match self.natural {
            Some(speed) => speed,
            None => self.straight,
        }
    }

    pub(super) fn set_mode(&mut self, mode: Mode) {
        match mode {
            Mode::Natural => {
                self.natural.get_or_insert(self.straight);
            }
            Mode::Straight => {
                self.straight = self.active_speed();
                self.natural = None;
            }
        }
    }

    pub(super) fn set_active_speed(&mut self, speed: Speed) {
        *self.natural.as_mut().unwrap_or(&mut self.straight) = speed;
    }

    pub(super) fn set_straight_percent(&mut self, percent: u8) {
        self.straight = Speed::Percent(percent);
        self.natural = None;
    }

    pub(super) fn set_natural_percent(&mut self, percent: u8) {
        self.natural = (percent != 0).then_some(Speed::Percent(percent));
    }

    pub(super) fn straight_percent(&self) -> Result<Value, i32> {
        self.straight.percent()
    }

    pub(super) fn natural_percent(&self) -> Result<Value, i32> {
        self.natural.map_or(Ok(Value::Int(0)), Speed::percent)
    }
}
