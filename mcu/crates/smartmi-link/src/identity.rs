//! Radio announcements for specific simulations. Version numbers describe
//! the reference dialogue, never an update candidate or installed firmware.
use core::fmt::Write;

use crate::{Frame, Model, wire::Line};

/// Versioned identity to exercise in a simulated exchange.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Revision {
    /// Evaporative Humidifier 2.
    Ca4V17,
    /// Standing Fan 2.
    Za3V13,
    /// Standing Fan 2S, early announcement.
    Za4V13,
    /// Standing Fan 2S, revised BLE version.
    Za4V14,
    /// ZA5 revision 0018.
    Za5V18,
    /// ZA5 revision 0024.
    Za5V24,
}

impl Revision {
    /// Exact model named on the radio.
    pub const fn model(self) -> Model {
        match self {
            Self::Ca4V17 => Model::Ca4,
            Self::Za3V13 => Model::Za3,
            Self::Za4V13 | Self::Za4V14 => Model::Za4,
            Self::Za5V18 | Self::Za5V24 => Model::Za5,
        }
    }

    /// MCU version, BLE product, BLE version. The early fans send the
    /// literal 1234 for BLE even when the MCU announces 0013.
    const fn versions(self) -> (u16, u16, u16) {
        match self {
            Self::Ca4V17 => (17, 1366, 17),
            Self::Za3V13 => (13, 1059, 1234),
            Self::Za4V13 => (13, 1058, 1234),
            Self::Za4V14 => (14, 1058, 14),
            Self::Za5V18 => (18, 2334, 18),
            Self::Za5V24 => (24, 2334, 24),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Announcement {
    Model,
    Version,
    Ble,
}

impl Announcement {
    pub(super) const fn first(revision: Option<Revision>) -> Self {
        match revision {
            Some(Revision::Ca4V17) => Self::Version,
            _ => Self::Model,
        }
    }

    pub(super) fn next(self, revision: Option<Revision>) -> Option<Self> {
        match (revision?, self) {
            (_, Self::Ble) => None,
            (Revision::Ca4V17, Self::Version) => Some(Self::Model),
            (Revision::Ca4V17, Self::Model) => Some(Self::Ble),
            (_, Self::Model) => Some(Self::Version),
            (_, Self::Version) => Some(Self::Ble),
        }
    }

    pub(super) fn frame(self, model: Model, revision: Option<Revision>) -> Option<Frame> {
        let mut line = Line::new();
        match self {
            Self::Model => write!(line, "model {}", model.id()),
            Self::Version => write!(line, "mcu_version {:04}", revision?.versions().0),
            Self::Ble => {
                let (_, id, version) = revision?.versions();
                write!(line, "ble_config set {id} {version:04}")
            }
        }
        .ok()?;
        Some(line.finish())
    }
}
