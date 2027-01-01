//! Installed slot length and CRC for 91:4. Read only the two OEM words.
//! Package metadata beyond these words belongs to the ESP32 updater.
use crate::flash_map;
/// Decode plausible header fields without validating the image CRC.
#[must_use]
pub fn slot_info(header: &[u8]) -> Option<(u32, u32)> {
    let h = slot_image::header(header)?;
    if !(slot_image::MIN_LEN..=flash_map::SLOT_LAYOUT.max_len).contains(&h.len) || h.crc == 0 {
        return None;
    }
    Some((h.len, h.crc))
}
/// Read the CRC and length words retained by the loader.
#[cfg(feature = "hal")]
fn header() -> [u8; slot_image::HEADER_LEN] {
    // SAFETY: both words fit in the primary flash slot.
    core::array::from_fn(|i| unsafe {
        core::ptr::read_volatile((flash_map::PRIMARY_SLOT.start as *const u8).add(i))
    })
}

/// Read the running slot header from flash.
#[cfg(feature = "hal")]
pub fn running_slot() -> Option<(u32, u32)> {
    slot_info(&header())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plausible_headers() {
        assert_eq!(slot_info(&[]), None);
        assert_eq!(slot_info(&[0xff; 8]), None);
        let mut h = [0; 8];
        h[..4].copy_from_slice(&123u32.to_le_bytes());
        h[4..].copy_from_slice(&slot_image::MIN_LEN.to_le_bytes());
        assert_eq!(slot_info(&h), Some((slot_image::MIN_LEN, 123)));
        h[4..].copy_from_slice(&(flash_map::SLOT_LAYOUT.max_len + 1).to_le_bytes());
        assert_eq!(slot_info(&h), None);
    }
}
