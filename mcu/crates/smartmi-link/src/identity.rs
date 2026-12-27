//! Radio announcements for specific simulations. Version numbers describe
//! the reference dialogue, never an update candidate or installed firmware.
use crate::Model;
use miot_session::Identity;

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
    pub(crate) const fn identity(self) -> Identity {
        let (version, product, ble) = match self {
            Self::Ca4V17 => ("0017", 1366, 17),
            Self::Za3V13 => ("0013", 1059, 1234),
            Self::Za4V13 => ("0013", 1058, 1234),
            Self::Za4V14 => ("0014", 1058, 14),
            Self::Za5V18 => ("0018", 2334, 18),
            Self::Za5V24 => ("0024", 2334, 24),
        };
        Identity {
            model: self.model().id(),
            version,
            ble: (product, ble),
        }
    }
}
