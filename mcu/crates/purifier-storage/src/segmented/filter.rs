//! Filter records have a different lifetime from preferences. A missing or
//! corrupt record must never invalidate a user's mode or be silently repaired.
use super::{PropertyLayout, crc};

#[derive(Clone, Copy)]
pub(super) enum Format {
    MinutesWithCrc,
    Seconds,
}

impl From<PropertyLayout> for Format {
    fn from(layout: PropertyLayout) -> Self {
        match layout {
            PropertyLayout::DirectRpm => Self::MinutesWithCrc,
            PropertyLayout::Indexed => Self::Seconds,
        }
    }
}

impl Format {
    pub(super) fn record(self, buffer: &mut [u8; 6]) -> (u16, &mut [u8]) {
        match self {
            Self::MinutesWithCrc => (0xe0, buffer),
            Self::Seconds => (0x0d, &mut buffer[..4]),
        }
    }

    pub(super) fn decode(self, bytes: &[u8]) -> Option<u32> {
        let raw = u32::from_le_bytes(bytes[..4].try_into().ok()?);
        match self {
            Self::MinutesWithCrc if crc(&bytes[..4]).to_le_bytes() == bytes[4..] => {
                Some(raw.saturating_mul(60))
            }
            Self::MinutesWithCrc => None,
            Self::Seconds => Some(raw),
        }
    }

    pub(super) fn encode(self, seconds: u32, bytes: &mut [u8]) {
        match self {
            Self::MinutesWithCrc => {
                let (payload, checksum) = bytes.split_at_mut(4);
                payload.copy_from_slice(&(seconds / 60).to_le_bytes());
                checksum.copy_from_slice(&crc(payload).to_le_bytes());
            }
            Self::Seconds => bytes.copy_from_slice(&seconds.to_le_bytes()),
        }
    }
}
