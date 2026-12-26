//! The reference version belongs to a simulated exchange, never to an update.
use crate::{Frame, wire::Line};
use core::fmt::Write;

/// Identity supplied by the selected board profile.
#[derive(Clone, Copy)]
pub struct Identity {
    /// Full MIoT identifier.
    pub model: &'static str,
    /// Four-digit revision used for protocol comparison.
    pub version: &'static str,
    /// BLE product number and BLE protocol revision.
    pub ble: (u16, u16),
}

#[derive(Clone, Copy)]
pub(super) enum Announcement {
    Model,
    Version,
    Ble,
}
impl Announcement {
    pub(super) fn next(self) -> Option<Self> {
        match self {
            Self::Model => Some(Self::Version),
            Self::Version => Some(Self::Ble),
            Self::Ble => None,
        }
    }
    pub(super) fn frame(self, id: Identity) -> Option<Frame> {
        let mut line = Line::new();
        match self {
            Self::Model => write!(line, "model {}", id.model),
            Self::Version => write!(line, "mcu_version {}", id.version),
            Self::Ble => write!(line, "ble_config set {} {:04}", id.ble.0, id.ble.1),
        }
        .ok()?;
        Some(line.finish())
    }
}
