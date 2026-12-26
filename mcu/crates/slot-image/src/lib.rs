#![no_std]
#![forbid(unsafe_code)]
//! The program image as the original bootloaders take it: its header, checksums and limits. The
//! packer seals images with it, the updates of the controller check them.
//!
//! The product registry lives in `product.rs`. Keeping the selector and
//! its image layout together lets the build script, firmware, packer and
//! simulator agree on a target without pulling the HAL into host tools.
//! See [Model] for the steps to register a product, including its tests.

/// Size of the CRC and length words.
pub const HEADER_LEN: usize = 8;
/// Minimum length accepted for both primary and staging slots.
pub const MIN_LEN: u32 = 0x1001;
/// Slot and SRAM bounds for image validation.
pub struct Layout {
    /// Base address of the slot.
    pub slot_base: u32,
    /// Offset of the vector table.
    pub vector_offset: u32,
    /// Maximum image length.
    pub max_len: u32,
    /// SRAM address range, with an inclusive upper bound for the stack pointer.
    pub ram: core::ops::Range<u32>,
}
/// Slot header words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Image CRC.
    pub crc: u32,
    /// Total image length.
    pub len: u32,
}
/// Decode the header words without validating the image.
#[must_use]
pub fn header(data: &[u8]) -> Option<Header> {
    (data.len() >= HEADER_LEN).then(|| Header {
        crc: word(data, 0),
        len: word(data, 4),
    })
}
/// Bytes of the slot header read by [`signed_version`]: the CRC and length words and the start of
/// the signature block (`docs/IMAGE_FORMAT.md`) up to its image length.
pub const SIGNED_HEADER_LEN: usize = 0x20;
/// The version in the signature block of a signed image, from the first [`SIGNED_HEADER_LEN`]
/// bytes of the slot: `(major, minor, patch, build)`. None for an image without a block, or with a block for another length. The signature
/// itself is the ESP32's to check; the slot CRC, which the bootloader checks, covers the block.
#[must_use]
pub fn signed_version(header: &[u8]) -> Option<(u16, u16, u16, u32)> {
    const MAGIC: &[u8; 4] = b"MSIG";
    if header.len() < SIGNED_HEADER_LEN || &header[8..12] != MAGIC {
        return None;
    }
    let half = |offset: usize| u16::from_le_bytes([header[offset], header[offset + 1]]);
    // Format 1, kind 1 (application), algorithm 1 (ECDSA P-256), a zero pad.
    if half(12) != 1 || header[14] != 1 || header[15] != 1 || half(22) != 0 {
        return None;
    }
    (word(header, 28) == word(header, 4)).then(|| (half(16), half(18), half(20), word(header, 24)))
}
/// Image validation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Image is too short.
    TooShort,
    /// Image is too long.
    TooLong,
    /// Header length differs from actual length.
    LengthMismatch,
    /// CRC does not match.
    CrcMismatch,
    /// Zero CRC disables integrity checking.
    ZeroCrc,
    /// Initial stack pointer is invalid.
    StackPointer,
    /// Reset vector is invalid.
    ResetVector,
}
impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl core::error::Error for Error {}
/// Four bits of the CRC at a time: a controller goes over its whole program
/// at each start.
const NIBBLES: [u32; 16] = {
    let mut table = [0; 16];
    let mut value = 0;
    while value < 16 {
        let mut crc = value as u32;
        let mut bit = 0;
        while bit < 4 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
            bit += 1;
        }
        table[value] = crc;
        value += 1;
    }
    table
};
/// The CRC of the original bootloaders, in parts.
pub struct Crc(u32);
impl Crc {
    /// Create a calculator with initial value zero.
    pub const fn new() -> Self {
        Self(0)
    }
    /// Add bytes to the calculation.
    pub fn update(&mut self, data: &[u8]) {
        for &byte in data {
            self.0 ^= u32::from(byte);
            for _ in 0..2 {
                self.0 = (self.0 >> 4) ^ NIBBLES[(self.0 & 15) as usize];
            }
        }
    }
    /// Finish without a final XOR.
    pub const fn finish(self) -> u32 {
        self.0
    }
}
impl Default for Crc {
    fn default() -> Self {
        Self::new()
    }
}
/// The CRC of the original bootloaders.
pub fn crc(data: &[u8]) -> u32 {
    let mut c = Crc::new();
    c.update(data);
    c.finish()
}
fn word(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}
/// Write the header and validate a complete image.
pub fn seal(image: &mut [u8], layout: &Layout) -> Result<Header, Error> {
    if image.len() < HEADER_LEN {
        return Err(Error::TooShort);
    }
    let len = u32::try_from(image.len()).map_err(|_| Error::TooLong)?;
    image[4..8].copy_from_slice(&len.to_le_bytes());
    let checksum = crc(&image[8..]);
    if checksum == 0 {
        return Err(Error::ZeroCrc);
    }
    image[..4].copy_from_slice(&checksum.to_le_bytes());
    verify(image, layout)
}
/// Validate a complete image before sending it.
pub fn verify(image: &[u8], layout: &Layout) -> Result<Header, Error> {
    let vector = usize::try_from(layout.vector_offset).map_err(|_| Error::TooShort)?;
    if image.len() < MIN_LEN as usize || vector.checked_add(8).is_none_or(|end| image.len() < end) {
        return Err(Error::TooShort);
    }
    if image.len() > layout.max_len as usize {
        return Err(Error::TooLong);
    }
    let header = header(image).ok_or(Error::TooShort)?;
    if usize::try_from(header.len).ok() != Some(image.len()) {
        return Err(Error::LengthMismatch);
    }
    if header.crc == 0 {
        return Err(Error::ZeroCrc);
    }
    if header.crc != crc(&image[8..]) {
        return Err(Error::CrcMismatch);
    }
    let sp = word(image, vector);
    if !sp.is_multiple_of(4) || sp <= layout.ram.start || sp > layout.ram.end {
        return Err(Error::StackPointer);
    }
    let reset = word(image, vector + 4);
    let start = layout
        .slot_base
        .checked_add(layout.vector_offset)
        .and_then(|v| v.checked_add(8));
    let end = layout.slot_base.checked_add(header.len);
    if reset & 1 == 0
        || !matches!((start, end), (Some(start), Some(end)) if (start..end).contains(&(reset & !1)))
    {
        return Err(Error::ResetVector);
    }
    Ok(header)
}

#[cfg(test)]
extern crate std;
#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;
    use std::vec::Vec;
    const LAYOUT: Layout = Layout {
        slot_base: 0x0800_c000,
        vector_offset: 0x200,
        max_len: 0x34000,
        ram: 0x2000_0000..0x2004_0000,
    };
    fn set_word(img: &mut [u8], offset: usize, value: u32) {
        img[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn image(len: usize) -> Vec<u8> {
        let mut img = vec![0xff; len];
        set_word(&mut img, 0x200, LAYOUT.ram.end);
        set_word(&mut img, 0x204, LAYOUT.slot_base + LAYOUT.vector_offset + 9);
        seal(&mut img, &LAYOUT).unwrap();
        img
    }
    fn refresh(img: &mut [u8]) {
        let c = crc(&img[8..]);
        set_word(img, 0, c);
    }
    #[test]
    fn a_signed_header_gives_its_version() {
        let mut h = vec![0xff; SIGNED_HEADER_LEN];
        set_word(&mut h, 4, 174_272);
        h[8..12].copy_from_slice(b"MSIG");
        h[12..16].copy_from_slice(&[1, 0, 1, 1]);
        for (offset, value) in [(16, 1u16), (18, 2), (20, 3), (22, 0)] {
            h[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        set_word(&mut h, 24, 0x17);
        set_word(&mut h, 28, 174_272);
        assert_eq!(signed_version(&h), Some((1, 2, 3, 0x17)));
        let mut other = h.clone();
        set_word(&mut other, 28, 174_273);
        assert_eq!(signed_version(&other), None, "a block for another length");
        let mut unsigned = h.clone();
        unsigned[8..12].fill(0xff);
        assert_eq!(signed_version(&unsigned), None, "an unsigned image");
        let mut kind = h.clone();
        kind[14] = 2;
        assert_eq!(signed_version(&kind), None, "another kind");
        assert_eq!(signed_version(&h[..SIGNED_HEADER_LEN - 1]), None);
    }
    #[test]
    fn a_short_image_is_refused() {
        assert_eq!(verify(&[], &LAYOUT), Err(Error::TooShort));
    }
    #[test]
    fn an_image_longer_than_the_slot_is_refused() {
        assert_eq!(
            verify(&vec![0; LAYOUT.max_len as usize + 1], &LAYOUT),
            Err(Error::TooLong)
        );
    }
    #[test]
    fn a_wrong_length_field_is_refused() {
        let mut img = image(MIN_LEN as usize);
        set_word(&mut img, 4, 0);
        assert_eq!(verify(&img, &LAYOUT), Err(Error::LengthMismatch));
    }
    #[test]
    fn a_crc_of_zero_is_refused() {
        let mut img = image(MIN_LEN as usize);
        set_word(&mut img, 0, 0);
        assert_eq!(verify(&img, &LAYOUT), Err(Error::ZeroCrc));
    }
    #[test]
    fn a_changed_byte_is_refused() {
        let mut img = image(MIN_LEN as usize);
        img[8] ^= 1;
        assert_eq!(verify(&img, &LAYOUT), Err(Error::CrcMismatch));
    }
    #[test]
    fn a_stack_pointer_of_zero_is_refused() {
        let mut img = image(MIN_LEN as usize);
        set_word(&mut img, 0x200, 0);
        refresh(&mut img);
        assert_eq!(verify(&img, &LAYOUT), Err(Error::StackPointer));
    }
    #[test]
    fn a_reset_vector_of_zero_is_refused() {
        let mut img = image(MIN_LEN as usize);
        set_word(&mut img, 0x204, 0);
        refresh(&mut img);
        assert_eq!(verify(&img, &LAYOUT), Err(Error::ResetVector));
    }
    #[test]
    fn the_crc_matches_the_original_and_is_the_same_in_parts() {
        // Confirmed with sim/stock-bootloader/image.rs::crc.
        assert_eq!(crc(b"123456789"), 0x2dfd_2d88);
        assert_eq!(crc(b""), 0);
        let mut c = Crc::new();
        c.update(b"1234");
        c.update(b"56789");
        assert_eq!(c.finish(), crc(b"123456789"));
    }
    #[test]
    fn only_lengths_from_the_minimum_to_the_slot_size_are_accepted() {
        assert_eq!(
            verify(&vec![0; MIN_LEN as usize - 1], &LAYOUT),
            Err(Error::TooShort)
        );
        for len in [MIN_LEN as usize, LAYOUT.max_len as usize] {
            let img = image(len);
            assert_eq!(verify(&img, &LAYOUT).unwrap().len as usize, len);
        }
        assert_eq!(
            verify(&vec![0; LAYOUT.max_len as usize + 1], &LAYOUT),
            Err(Error::TooLong)
        );
        let layout = Layout {
            vector_offset: MIN_LEN,
            ..LAYOUT
        };
        assert_eq!(
            verify(&vec![0; MIN_LEN as usize], &layout),
            Err(Error::TooShort)
        );
    }
    #[test]
    fn a_wrong_header_is_refused_and_a_crc_of_zero_is_never_sealed() {
        let mut img = image(MIN_LEN as usize);
        set_word(&mut img, 4, MIN_LEN + 1);
        assert_eq!(verify(&img, &LAYOUT), Err(Error::LengthMismatch));
        set_word(&mut img, 4, MIN_LEN);
        set_word(&mut img, 0, 0);
        assert_eq!(verify(&img, &LAYOUT), Err(Error::ZeroCrc));
        assert_eq!(
            seal(&mut vec![0; MIN_LEN as usize], &LAYOUT),
            Err(Error::ZeroCrc)
        );
    }
    #[test]
    fn a_single_flipped_bit_is_refused() {
        let original = image(MIN_LEN as usize);
        for pos in [
            8,
            9,
            0x1ff,
            0x200,
            0x204,
            0x208,
            0x800,
            MIN_LEN as usize - 1,
        ] {
            for bit in 0..8 {
                let mut img = original.clone();
                img[pos] ^= 1 << bit;
                assert_eq!(verify(&img, &LAYOUT), Err(Error::CrcMismatch));
            }
        }
    }
    #[test]
    fn the_stack_pointer_must_be_aligned_and_inside_ram() {
        let mut img = image(MIN_LEN as usize);
        for sp in [LAYOUT.ram.start, LAYOUT.ram.end + 4, LAYOUT.ram.start + 1] {
            set_word(&mut img, 0x200, sp);
            refresh(&mut img);
            assert_eq!(verify(&img, &LAYOUT), Err(Error::StackPointer));
        }
        for sp in [LAYOUT.ram.start + 4, LAYOUT.ram.end] {
            set_word(&mut img, 0x200, sp);
            refresh(&mut img);
            assert!(verify(&img, &LAYOUT).is_ok());
        }
    }
    #[test]
    fn the_reset_vector_must_be_thumb_code_inside_the_image() {
        let mut img = image(MIN_LEN as usize);
        let start = LAYOUT.slot_base + LAYOUT.vector_offset + 8;
        for reset in [start, start - 1, (LAYOUT.slot_base + MIN_LEN + 1) | 1] {
            set_word(&mut img, 0x204, reset);
            refresh(&mut img);
            assert_eq!(verify(&img, &LAYOUT), Err(Error::ResetVector));
        }
        set_word(&mut img, 0x204, start | 1);
        refresh(&mut img);
        assert!(verify(&img, &LAYOUT).is_ok());
    }
}

pub mod product;
pub use product::{Hardware, Model};
