//! Select a product from products/purifier/<selector>/mod.rs. Its declaration
//! binds an application to an electrical assembly, a loader and a radio.
//! For another product see registry.rs. Electrical component requirements
//! are in mcu/crates/drivers/timing.rs and loader maps in mcu/loaders/purifier.rs.
//! [Target] covers all builds. [BufferedModel] and [PolledModel] narrow the selection
//! to the appropriate typed peripherals. Boot and memory code consume the same
//! contracts as the linker, packer and inspection tool.
#![no_std]
#![forbid(unsafe_code)]
use slot_image::{Error, crc, word};
#[path = "../../boards/purifier/mod.rs"]
pub mod boards;
pub mod boot;
#[path = "../../crates/drivers/timing.rs"]
pub mod devices;
pub mod memory;
pub mod resources;
pub mod segment_keys;
pub mod segment_resources;
pub mod segments;
pub mod sensors;
pub use boards::{Board, Hardware};
#[path = "catalogue.rs"]
pub mod catalogue;
pub use catalogue::{Product, SettingsMap};
mod calibration;
pub mod motor;
pub mod numeric;
pub mod outputs;
pub mod protocol;
pub mod storage;
pub mod tone;
pub mod transport;
pub mod wire;
use boot::Transfer;

mod registry;
mod selectors;
pub use selectors::{BufferedModel, Model, PolledModel};

impl core::str::FromStr for BufferedModel {
    type Err = &'static str;
    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::all()
            .find(|board| board.id() == id)
            .ok_or("unknown buffered product selector")
    }
}

impl BufferedModel {
    /// Stable model suffix used by the build and radio.
    pub const fn id(self) -> &'static str {
        self.product().identity.id
    }

    /// See [Target::base].
    pub const fn base(self) -> u32 {
        Target::Buffered(self).base()
    }
    /// See [Target::ram_bytes].
    pub const fn ram_bytes(self) -> u32 {
        Target::Buffered(self).ram_bytes()
    }
    /// See [Target::payload_limit].
    pub const fn payload_limit(self) -> usize {
        Target::Buffered(self).payload_limit()
    }
    /// See [Target::program_len].
    pub const fn program_len(self, used: usize) -> usize {
        Target::Buffered(self).program_len(used)
    }
    /// See [Target::transfer_len].
    pub fn transfer_len(self, used: usize) -> Result<usize, Error> {
        Target::Buffered(self).transfer_len(used)
    }
    /// See [Target::vector_offset].
    pub const fn vector_offset(self) -> usize {
        Target::Buffered(self).vector_offset()
    }
    /// See [Target::seal].
    pub fn seal(self, image: &mut [u8], used: usize) -> Result<(), Error> {
        Target::Buffered(self).seal(image, used)
    }
    /// See [Target::verify].
    pub fn verify(self, image: &[u8]) -> Result<&[u8], Error> {
        Target::Buffered(self).verify(image)
    }
}

/// Firmware identity for the linker, packer and simulator, grouped by I/O
/// bindings. Each product declares its own display, schedule and loader.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    /// Buffered peripheral handles. Execution is selected by the product.
    Buffered(BufferedModel),
    /// Direct register access to the board peripherals.
    Polled(PolledModel),
}

impl Target {
    /// All packable controllers, including unqualified images.
    pub fn all() -> impl Iterator<Item = Self> {
        Model::ALL.iter().copied().map(Model::target)
    }

    /// Resolve a registered selector at compile time.
    pub const fn selected(id: &str) -> Option<Self> {
        let mut models = Model::ALL;
        while let [model, rest @ ..] = models {
            if model.product().identity.id.eq_ignore_ascii_case(id) {
                return Some(model.target());
            }
            models = rest;
        }
        None
    }

    /// Identity independent of the electrical adapter.
    pub const fn model(self) -> Model {
        match self {
            Self::Buffered(model) => model.model(),
            Self::Polled(model) => model.model(),
        }
    }

    /// Product specification for this target.
    pub const fn product(self) -> &'static Product {
        self.model().product()
    }

    /// Narrow to a target with buffered peripheral handles.
    pub const fn buffered(self) -> Option<BufferedModel> {
        match self {
            Self::Buffered(model) => Some(model),
            Self::Polled(_) => None,
        }
    }

    /// Narrow to a target with directly polled peripheral registers.
    pub const fn polled(self) -> Option<PolledModel> {
        match self {
            Self::Buffered(_) => None,
            Self::Polled(model) => Some(model),
        }
    }

    /// The build identity, file stem and CortexSim product selector.
    pub const fn id(self) -> &'static str {
        self.product().identity.id
    }

    /// HAL pin handles for the buffered adapter. Direct register I/O uses the board pin map.
    pub const fn hal_binding(self) -> Option<Hardware> {
        match self {
            Self::Buffered(m) => Some(m.hardware()),
            Self::Polled(_) => None,
        }
    }

    /// Address of the first installed vector word.
    pub const fn base(self) -> u32 {
        self.memory().program.start
    }

    /// SRAM of the linked processor model, before reservations.
    pub const fn ram_bytes(self) -> u32 {
        self.memory().ram.len
    }

    /// Executable bytes in the observed transfer, including any padding.
    pub const fn payload_limit(self) -> usize {
        self.memory().program.len as usize
    }

    /// Length of the executable region for a program of this size, padding
    /// included.
    #[must_use]
    pub const fn program_len(self, used: usize) -> usize {
        self.transfer().program_len(used, self.payload_limit())
    }

    /// Number of bytes to allocate before filling an envelope.
    pub fn transfer_len(self, used: usize) -> Result<usize, Error> {
        if used < 8 {
            return Err(Error::TooShort);
        }
        if used > self.payload_limit() {
            return Err(Error::TooLong);
        }
        Ok(match self.transfer() {
            Transfer::Slot => used + self.vector_offset(),
            Transfer::LengthPrefixed => used + 12,
            Transfer::Padded => self.payload_limit() + 6,
        })
    }

    /// Offset of the initial stack pointer within a transfer.
    pub const fn vector_offset(self) -> usize {
        match self.transfer() {
            Transfer::Slot => self.loader().header_bytes() as usize,
            Transfer::LengthPrefixed => 8,
            Transfer::Padded => 0,
        }
    }

    /// Insert checksums into a prefilled envelope with the payload at
    /// [the model's offset](Self::vector_offset). Supply the unpadded length.
    pub fn seal(self, image: &mut [u8], used: usize) -> Result<(), Error> {
        if image.len() != self.transfer_len(used)? {
            return Err(Error::LengthMismatch);
        }
        if self.transfer() == Transfer::Slot {
            return slot_image::seal(image, &self.memory().slot()).map(|_| ());
        }
        let crc_pos = image.len() - 4;
        if self.transfer() == Transfer::LengthPrefixed {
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
    /// including any fixed-size padding but excluding all transport verification bytes.
    pub fn verify(self, image: &[u8]) -> Result<&[u8], Error> {
        if self.transfer() == Transfer::Slot {
            slot_image::verify(image, &self.memory().slot())?;
            return Ok(&image[self.vector_offset()..]);
        }
        let used = match self.transfer() {
            Transfer::LengthPrefixed if image.len() >= 8 => word(image, 4) as usize,
            Transfer::LengthPrefixed => return Err(Error::TooShort),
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
        let valid = match self.transfer() {
            Transfer::LengthPrefixed => word(image, 0) == crc(data),
            _ => image[used..end] == checksums(data),
        };
        if !valid {
            return Err(Error::CrcMismatch);
        }
        let sp = word(data, 0);
        let ram = self.memory().ram;
        if !sp.is_multiple_of(8) || !(ram.start < sp && sp <= ram.end()) {
            return Err(Error::StackPointer);
        }
        let reset = word(data, 4);
        if reset & 1 == 0 || !(self.base() + 8..self.base() + used as u32).contains(&(reset & !1)) {
            return Err(Error::ResetVector);
        }
        Ok(data)
    }
}

impl core::str::FromStr for Target {
    type Err = &'static str;
    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::all()
            .find(|t| t.id() == id)
            .ok_or("unknown purifier selector")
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
    fn all_model_names_round_trip() {
        for board in Target::all() {
            assert_eq!(board.id().parse(), Ok(board));
        }
        assert!("".parse::<Target>().is_err());
    }

    // Only the format is observable here. Packing checks the ELF identity.
    fn check_readers(source: Target, bytes: &[u8]) {
        for reader in Target::all() {
            let pair = (source.hal_binding(), reader.hal_binding());
            let same_format = pair.0 == pair.1
                || matches!(
                    pair,
                    (Some(Hardware::Mb5Board), Some(Hardware::AcM15ScB01))
                        | (Some(Hardware::AcM15ScB01), Some(Hardware::Mb5Board))
                );
            assert_eq!(
                reader.verify(bytes).is_ok(),
                same_format,
                "{source:?} read as {reader:?}"
            );
        }
    }

    // A slot must exceed the loader's minimum length. For transfer files
    // use a short program so padding and overhead are easy to inspect.
    fn sample(t: Target) -> (std::vec::Vec<u8>, usize) {
        let (used, stack, len) = match t.hal_binding() {
            Some(Hardware::AcM6B01) => (0x1000, 0x2003_fff0_u32, 0x1200),
            Some(Hardware::Meb1Board) => (16, 0x2000_1000, 28),
            Some(Hardware::Mb5Board) | Some(Hardware::AcM15ScB01) => (16, 0x2000_1000, 227_330),
            None => (16, 0x2000_2000, 56_322),
            Some(Hardware::Za1Board) => (16, 0x2000_1000, 236_695),
        };
        assert_eq!(t.transfer_len(used), Ok(len));
        let mut bytes = vec![0xff; len];
        let start = t.vector_offset();
        bytes[start..start + 4].copy_from_slice(&stack.to_le_bytes());
        bytes[start + 4..start + 8].copy_from_slice(&(t.base() + 9).to_le_bytes());
        (bytes, used)
    }

    #[test]
    fn each_model_has_its_file_length_padding_and_checksums() {
        for t in Target::all() {
            let (mut bytes, used) = sample(t);
            let start = t.vector_offset();
            let n = bytes.len();
            // The packer must overwrite uninitialised padding.
            bytes[start + used..].fill(0);
            t.seal(&mut bytes, used).unwrap();
            let body = t.verify(&bytes).unwrap();
            assert_eq!(word(body, 4), t.base() + 9);
            check_readers(t, &bytes);
            match t.hal_binding() {
                Some(Hardware::AcM6B01) => {
                    assert_eq!(body, &bytes[start..]);
                    assert_eq!(word(&bytes, 4), 0x1200);
                }
                Some(Hardware::Meb1Board) => assert_eq!(word(&bytes, 4), 16),
                _ => assert!(body[used..].iter().all(|b| *b == 0xff)),
            }
            assert!(t.verify(&bytes[..n - 1]).is_err());
            assert_eq!(t.transfer_len(t.payload_limit() + 1), Err(Error::TooLong));
            bytes[start + 8] ^= 1;
            assert_eq!(t.verify(&bytes), Err(Error::CrcMismatch));
            if t.hal_binding() == Some(Hardware::AcM6B01) {
                continue; // Only transfer files have a second, outer CRC.
            }
            let outer = crc(&bytes[..n - 4]);
            bytes[n - 4..].copy_from_slice(&outer.to_le_bytes());
            assert_eq!(t.verify(&bytes), Err(Error::CrcMismatch));
        }
    }

    #[test]
    fn a_bad_stack_reset_or_length_is_refused_on_every_model() {
        for t in Target::all() {
            assert!(t.verify(&[0; 7]).is_err());
            let (mut bytes, used) = sample(t);
            let start = t.vector_offset();
            bytes[start..start + 4].fill(0);
            assert_eq!(t.seal(&mut bytes, used), Err(Error::StackPointer));
            bytes[start..start + 4].copy_from_slice(&0x2000_1000u32.to_le_bytes());
            bytes[start + 4..start + 8].fill(0);
            assert_eq!(t.seal(&mut bytes, used), Err(Error::ResetVector));
        }
    }
}
