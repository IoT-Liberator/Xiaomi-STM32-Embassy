//! Filter records have a different lifetime from preferences. A missing or
//! corrupt record must never invalidate a user's mode or be silently repaired.
use super::{FilterRecord, crc};

pub(super) fn record(format: FilterRecord, buffer: &mut [u8; 6]) -> (u16, &mut [u8]) {
    match format {
        FilterRecord::MinutesWithCrc => (0xe0, buffer),
        FilterRecord::Seconds => (0x0d, &mut buffer[..4]),
    }
}

pub(super) fn decode(format: FilterRecord, bytes: &[u8]) -> Option<u32> {
    let raw = u32::from_le_bytes(bytes[..4].try_into().ok()?);
    match format {
        FilterRecord::MinutesWithCrc if crc(&bytes[..4]).to_le_bytes() == bytes[4..] => {
            Some(raw.saturating_mul(60))
        }
        FilterRecord::MinutesWithCrc => None,
        FilterRecord::Seconds => Some(raw),
    }
}

pub(super) fn encode(format: FilterRecord, seconds: u32, bytes: &mut [u8]) {
    match format {
        FilterRecord::MinutesWithCrc => {
            let (payload, checksum) = bytes.split_at_mut(4);
            payload.copy_from_slice(&(seconds / 60).to_le_bytes());
            checksum.copy_from_slice(&crc(payload).to_le_bytes());
        }
        FilterRecord::Seconds => bytes.copy_from_slice(&seconds.to_le_bytes()),
    }
}
