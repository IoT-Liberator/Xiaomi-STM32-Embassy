//! Read the 3H running slot. The MSIG fields are decoded by crates/slot-image/src/lib.rs.
//! crates/link-service/src/firmware_version.rs chooses what to report over MIIO 91:5.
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
/// Read only the header bytes needed by the selected decoder.
#[cfg(feature = "hal")]
fn header<const N: usize>() -> [u8; N] {
    // SAFETY: both slot_image header lengths fit in the primary flash slot.
    core::array::from_fn(|i| unsafe {
        core::ptr::read_volatile((flash_map::PRIMARY_SLOT.start as *const u8).add(i))
    })
}

/// Read the running slot header from flash.
#[cfg(feature = "hal")]
pub fn running_slot() -> Option<(u32, u32)> {
    slot_info(&header::<{ slot_image::HEADER_LEN }>())
}
/// The version in the signature block of the running slot, when the image is signed.
#[cfg(feature = "hal")]
pub fn running_version() -> Option<(u16, u16, u16, u32)> {
    slot_image::signed_version(&header::<{ slot_image::SIGNED_HEADER_LEN }>())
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
