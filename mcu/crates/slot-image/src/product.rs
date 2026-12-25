//! Transfer envelopes for the four boards other than the 3H. The envelope is never
//! mapped at the execution address. The bootloader and installation rules are
//! outside this module.
use crate::{Error, crc, word};

/// Where a file of the program shared by 4, 4 Pro and Smartmi names its board: the
/// last bytes that all three envelopes have in common.
pub const TAG: u32 = 0x0803_BC80;
/// Vector table of that program. It is the one of 4 and 4 Pro. The file of the
/// Smartmi repeats it at its own start.
pub const SHARED_BASE: u32 = 0x0800_8000;

/// A model also selects its startup map and transfer format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Xiaomi Elite.
    Meb1,
    /// Xiaomi 4.
    Mb5,
    /// Xiaomi 4 Pro.
    Vb4,
    /// Smartmi.
    Za1,
}

impl Target {
    /// Stable model suffix, also the Cargo feature name.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Meb1 => "meb1",
            Self::Mb5 => "mb5",
            Self::Vb4 => "vb4",
            Self::Za1 => "za1",
        }
    }

    /// The name of the board in its file, for the boards that share a program.
    pub const fn tag(self) -> Option<[u8; 16]> {
        match self {
            Self::Meb1 => None,
            Self::Mb5 => Some(*b"mb5 stock-loader"),
            Self::Vb4 => Some(*b"vb4 stock-loader"),
            Self::Za1 => Some(*b"za1 stock-loader"),
        }
    }

    /// Address of the first vector word in the MCU address space.
    pub const fn base(self) -> u32 {
        match self {
            Self::Za1 => 0x0800_2000,
            _ => 0x0800_8000,
        }
    }

    /// RAM of the linker scripts, not a physical chip ID.
    pub const fn ram_bytes(self) -> u32 {
        1024 * match self {
            Self::Meb1 => 256,
            Self::Mb5 | Self::Vb4 => 48,
            Self::Za1 => 64,
        }
    }

    /// Size available for executable bytes in the observed transfer envelope.
    /// This does not establish a writable flash boundary on a physical board.
    pub const fn payload_limit(self) -> usize {
        match self {
            Self::Meb1 => 0x38000,
            Self::Mb5 | Self::Vb4 => 0x377fc,
            Self::Za1 => 236_689,
        }
    }

    /// Length of the executable region for a program of this size, padding
    /// included.
    #[must_use]
    pub const fn program_len(self, used: usize) -> usize {
        match self {
            Self::Meb1 => used,
            _ => self.payload_limit(),
        }
    }

    /// Number of bytes to allocate before filling an envelope.
    pub fn transfer_len(self, used: usize) -> Result<usize, Error> {
        if used < 8 {
            return Err(Error::TooShort);
        }
        if used > self.payload_limit() {
            return Err(Error::TooLong);
        }
        Ok(match self {
            Self::Meb1 => used + 12,
            _ => self.payload_limit() + 6,
        })
    }

    /// Offset of the initial stack pointer within a transfer.
    pub const fn vector_offset(self) -> usize {
        match self {
            Self::Meb1 => 8,
            _ => 0,
        }
    }

    /// Insert checksums into a prefilled envelope with the payload at
    /// [the model's offset](Self::vector_offset). Supply the unpadded length.
    pub fn seal(self, image: &mut [u8], used: usize) -> Result<(), Error> {
        if image.len() != self.transfer_len(used)? {
            return Err(Error::LengthMismatch);
        }
        let crc_pos = image.len() - 4;
        if self == Self::Meb1 {
            let checksum = crc(&image[8..crc_pos]);
            image[..4].copy_from_slice(&checksum.to_le_bytes());
            image[4..8].copy_from_slice(&(used as u32).to_le_bytes());
        } else {
            let end = crc_pos - 2;
            image[used..end].fill(0xff);
            let pair = checksums(&image[..end]);
            image[end..crc_pos].copy_from_slice(&pair);
        }
        let outer = crc(&image[..crc_pos]);
        image[crc_pos..].copy_from_slice(&outer.to_le_bytes());
        self.verify(image)?;
        Ok(())
    }

    /// Validate the observed envelope and return the executable region,
    /// including any GD32 padding but excluding all transport verification bytes.
    pub fn verify(self, image: &[u8]) -> Result<&[u8], Error> {
        let used = match self {
            Self::Meb1 if image.len() >= 8 => word(image, 4) as usize,
            Self::Meb1 => return Err(Error::TooShort),
            _ => self.payload_limit(),
        };
        if image.len() != self.transfer_len(used)? {
            return Err(Error::LengthMismatch);
        }
        let end = image.len() - 4;
        if word(image, end) != crc(&image[..end]) {
            return Err(Error::CrcMismatch);
        }
        let data = &image[self.vector_offset()..][..used];
        let valid = match self {
            Self::Meb1 => word(image, 0) == crc(data),
            _ => image[used..end] == checksums(data),
        };
        if !valid {
            return Err(Error::CrcMismatch);
        }
        let sp = word(data, 0);
        if !sp.is_multiple_of(8) || !(0x2000_0000 < sp && sp <= 0x2000_0000 + self.ram_bytes()) {
            return Err(Error::StackPointer);
        }
        let reset = word(data, 4);
        if reset & 1 == 0 || !(self.base() + 8..self.base() + used as u32).contains(&(reset & !1)) {
            return Err(Error::ResetVector);
        }
        Ok(data)
    }
}

fn checksums(data: &[u8]) -> [u8; 2] {
    data.iter()
        .fold([0u8, 0], |[sum, xor], &v| [sum.wrapping_add(v), xor ^ v])
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec;
    #[test]
    fn model_transfer_envelopes() {
        for (t, n) in [
            (Target::Meb1, 28),
            (Target::Mb5, 227330),
            (Target::Vb4, 227330),
            (Target::Za1, 236695),
        ] {
            let mut bytes = vec![0; t.transfer_len(16).unwrap()];
            let start = t.vector_offset();
            bytes[start..start + 4].copy_from_slice(&0x2000_1000u32.to_le_bytes());
            bytes[start + 4..start + 8].copy_from_slice(&(t.base() + 9).to_le_bytes());
            t.seal(&mut bytes, 16).unwrap();
            assert_eq!(bytes.len(), n);
            let body = t.verify(&bytes).unwrap();
            assert_eq!(word(body, 4), t.base() + 9);
            if t == Target::Meb1 {
                assert_eq!(word(&bytes, 4), 16);
            } else {
                assert!(body[16..].iter().all(|b| *b == 0xff));
            }
            assert!(t.verify(&bytes[..n - 1]).is_err());
            bytes[start + 10] ^= 1;
            assert_eq!(t.verify(&bytes), Err(Error::CrcMismatch));
            let outer = crc(&bytes[..n - 4]);
            bytes[n - 4..].copy_from_slice(&outer.to_le_bytes());
            assert_eq!(t.verify(&bytes), Err(Error::CrcMismatch));
            assert_eq!(t.transfer_len(t.payload_limit() + 1), Err(Error::TooLong));
        }
    }
    #[test]
    fn reject_invalid_vectors_and_short_inputs() {
        for t in [Target::Meb1, Target::Mb5, Target::Vb4, Target::Za1] {
            assert!(t.verify(&[0; 7]).is_err());
            let mut bytes = vec![0; t.transfer_len(16).unwrap()];
            assert_eq!(t.seal(&mut bytes, 16), Err(Error::StackPointer));
            let start = t.vector_offset();
            bytes[start..start + 4].copy_from_slice(&0x2000_1000u32.to_le_bytes());
            assert_eq!(t.seal(&mut bytes, 16), Err(Error::ResetVector));
        }
    }
}
