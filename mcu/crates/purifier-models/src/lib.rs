//! Model, startup map and transfer format. The 3H loader keeps its slot header.
//! [Target] covers every build. [Model] identifies the OLED subset consumed by
//! the Embassy runtime, EEPROM codecs and OLED scenario matrix.
//! Other controllers use a transfer envelope around the program.
//!
//! Adding an OLED revision? Follow these lists in order.
//! 1. Always register the selector and its wire identity. See [Model] for
//!    the firmware files, independent scenarios and both CI workflows.
//! 2. Register the exact reference image and packet expectations for that
//!    identity. The comparison build script already packs every selector.
//! 3. Only a different electrical design needs the [Hardware] checklist.
//!    Review the loader, peripherals, calibration and protection paths.
//!
//! For a new identity on an existing board, the board feature reuses the
//! entire wiring map. For example, an Elite variant uses `purifier-boards/meb1`
//! and the existing `boards/purifier-boards/src/board/meb1.rs`.
//! apps/purifier/Cargo.toml declares the product features. The radio identity
//! belongs to crates/profiles/src/wire.rs. Paths start at mcu/.
//! The low-level slot header codec lives in slot-image. The registry and
//! transfer rules stay together so a selector always has one memory map.
#![no_std]
#![forbid(unsafe_code)]
use slot_image::{Error, crc, word};

/// A product selector names one firmware image. Multiple products can share
/// a [Hardware] design. This registry selects executable purifier images.
/// An appliance that keeps its original MCU firmware has no entry here.
///
/// # Which selector does the simulator use?
///
/// A revision can reuse a board without inheriting its radio identity.
/// For example, a hypothetical `mb5r` with the electronics of `mb5` would
/// have `model.id() == "mb5r"` and `model.hardware().reference().id() == "mb5"`.
///
/// | Consumer | Lookup for that revision |
/// | --- | --- |
/// | Build output and MIIO profile | Exact `mb5r` selector |
/// | `xtask sim` suites and `check_elf` register expectations | [Hardware::reference] → `mb5` |
/// | Packed scenarios (`sim/cortexsim/tests/harness/image.rs`) | `reference_board_id()` → independent expected board → `mb5` |
/// | Transfer comparison (`sim/comparison/purifiers/main.rs`) | `Product::by_id(self.selector)` → exact `mb5r` in the pinned CortexSim registry |
///
/// The comparison must identify the right reference image and UART contract.
/// An unknown transfer selector cannot fall back to the shared board.
/// The 3H slot harness loads by hardware and still checks the exact identity.
///
/// # Adding a model on existing hardware
///
/// For a product with the 4's electronics, EEPROM, panel, controls and loader,
/// the complete firmware edit set is four files (relative to mcu/).
///
/// 1. Here add the variant, ALL entry, id, parser message and hardware arm.
///    Use `Hardware::Mb5`. Layout and transfer rules below follow that choice.
/// 2. `apps/purifier/Cargo.toml` — add a selector using the same feature list
///    as mb5, including `purifier-boards/mb5`.
/// 3. `apps/purifier/src/model.rs` — bind the selector to MODEL. The existing
///    output policy is selected by hardware. `apps/purifier/build.rs` selects
///    the peripherals and linker layout. See `apps/purifier/src/runtime/ports.rs`
///    for the shared `PURIFIER_MODEL` marker on this hardware.
/// 4. `crates/profiles/src/wire.rs` — add the product and lookup arm. Set
///    the full MIIO name, bindings and speeds. Reuse proven data where equal.
///
/// The envelope tests below exercise every selector in Target::all() as both writer
/// and reader. The following files register build and test coverage
/// (relative to the repository root).
///
/// * `sim/cortexsim/tests/harness/profile.rs` — add the expected board,
///   column label and MIIO name to product(). Hardware expectations stay shared.
/// * `sim/cortexsim/tests/functions/model_expectations.md` — add the column in ALL order. The executable
///   contract is compiled into `sim/cortexsim/tests/functions/main.rs` with `include_str!`.
/// * `.github/workflows/cortexsim.yml` — add the selector to the batch matrix.
///   The shared suites and register checks live in `mcu/xtask/src/sim.rs`
///   and `sim/cortexsim/examples/check_elf.rs`. Review the affected board
///   lists in `sim/cortexsim/defects/*.patch` before running mutations.
///
/// * `.github/workflows/rust.yml` — add the build loop entry and ELF upload path.
///
/// The same batch runs the public UART comparison. It uses the product ID,
/// even on shared hardware. The following files register a new product that reuses
/// existing packet plans. Verify each expectation against its own reference.
///
/// * `sim/comparison/purifiers/main.rs` registers the exact test in stock_images!
///   and selects the receiver from the independent hardware expectation.
///   Confirm the simulator lookup above before adding a transfer image.
/// * `sim/comparison/purifiers.txt` pins the identity, region, version and digest.
///   The public check reads the version without downloading a reference image.
/// * `sim/comparison/purifiers/profiles.rs` — add an entry in for_selector
///   with measured clock and stop values, metadata, property queries, update
///   policy, poll intervals and packet plans. Only new packet sequences need
///   new constants in `sim/comparison/purifiers/uart/timing.rs`.
///
/// Without a verified reference the comparison remains unqualified. Only the
/// private run reads the authorized original. Review exceptions independently.
/// For Cortex-M0 products see [Target] and the segment panel entry in
/// `apps/purifier/src/runtime/segments/mod.rs`. Packaging does not grant installation.
///
/// Keep README.md and `docs/{BUILD_TARGETS,PURIFIER_PROFILES}.md` in sync.
/// Distribution is separate. Only after physical qualification record
/// `docs/UNITS.md` and review `mcu/xtask/src/release.rs`.
///
/// # When the hardware differs
///
/// Follow [Hardware] below for additional changes. A panel-free purifier
/// belongs in apps/purifier. Other appliance families own their control loops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// Xiaomi 3H.
    Mb3,
    /// Xiaomi Elite.
    Meb1,
    /// Xiaomi 4.
    Mb5,
    /// Xiaomi 4 Pro.
    Vb4,
    /// Smartmi.
    Za1,
}

/// Electrical design and loader shared by compatible product selectors.
/// A product's MIIO name and selector are independent of this choice.
///
/// For a new design add a variant, reference product and layout here.
/// The paths below start in mcu/.
///
/// * In boards/purifier-boards register the HAL and time driver in Cargo.toml.
///   Under src/ register SELECTED and wiring in `board/mod.rs` and add a map
///   like `board/mb5.rs` with the clock, wiring and reset levels for that design.
///   `board/pinout.rs` binds CLOCKS, MOTOR and REFERENCE. Follow `clocks/mod.rs`
///   for clock setup, `board/idle.rs` and `init.rs` for safe levels and power
///   sequencing, and `resources/mod.rs` and `resources/motor.rs` for ownership
///   and the final drive interlock.
/// * In drivers/ check feature conditions (including negations) in `mod.rs`,
///   `io.rs`, `i2c.rs`, `contacts/{mod,interrupts}.rs`, `fan/gated_timer.rs`,
///   `deadline.rs`, `supervisor_timer.rs`, `critical.rs`, `debug_halt.rs`, `watchdog.rs`,
///   `lights/mod.rs`, `buzzer/{mod,fixed,sequence}.rs`, `pwm.rs`, `oled.rs` and
///   `air_treatment.rs`. Add drivers only for new peripherals.
/// * Boot support lives in `boot/mod.rs`, `retained_state/backup_registers.rs`, `identity.rs`, `flash.rs`,
///   `loader.rs` (page mark), `receive.rs` (staged transfer) and the 3H slot
///   modules `flash_map.rs`, `retained_state/ram.rs`, `handoff.rs`, `slot_identity.rs`, `update_entry.rs`.
///   New architectures may need memory.x, both build.rs files, xtask/src/
///   {main,board,cargo,product,pack}.rs and different vector counts.
/// * In crates/ choose profiles/src/{lib,motor,tone}.rs and sensor calibration
///   in product-inputs/src/{lib,particles}.rs. Select an EEPROM map in
///   `purifier-storage/src/layout.rs`. Its `layout/` directory holds each map
///   and the common settings codec. Choose keys and display in
///   ui/src/{keys/layout,panel/product}.rs. Generate new art
///   with ui/assets/src/main.rs and the sources under ui/assets/. New MIIO fields involve miio-device/src/
///   profile.rs and `link-service/src/host_link/write_models.rs`.
/// * In apps/purifier/src check `model.rs`, `lib.rs`, `storage/mod.rs`,
///   `motor/outputs.rs` and `health.rs` (Elite can qualify without a host reply).
///   `main.rs` enters `runtime/ports.rs` on every OLED board. Inspect the shared
///   event loop in `runtime/control.rs`,
///   plus `sensors/`, `ui/` and `boot/` according to the hardware.
///   Select the update receiver in `runtime/update.rs`.
///   For the first panel-free board omit the UI dependency, pins and tasks
///   together while keeping control and motor supervision.
/// * Extend host fixtures near each affected crate, apps/purifier/tests/replay.rs,
///   the board's `drivers/contacts/tests.rs` and `sim/cortexsim/examples/check_elf/profile.rs`. The external
///   simulator must support the hardware. In sim/cortexsim/tests review
///   `harness/{profile,unit,sim,image,run_ends}.rs`,
///   loader, restart, `sensor_bus`, `main_loop_timing`, the relevant peripheral suites and
///   functions/ scenarios. Select suites in `mcu/xtask/src/sim.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hardware {
    /// 3H.
    Mb3,
    /// Elite.
    Meb1,
    /// 4.
    Mb5,
    /// 4 Pro.
    Vb4,
    /// Smartmi.
    Za1,
}

impl Hardware {
    /// Reference unit for the pin map, Cargo board feature and packed-image
    /// scenarios. The stock comparison selects the 3H slot by hardware.
    /// Transfer images use the product selector in CortexSim Product::by_id.
    #[must_use]
    pub const fn reference(self) -> Model {
        match self {
            Self::Mb3 => Model::Mb3,
            Self::Meb1 => Model::Meb1,
            Self::Mb5 => Model::Mb5,
            Self::Vb4 => Model::Vb4,
            Self::Za1 => Model::Za1,
        }
    }
}

impl core::str::FromStr for Model {
    type Err = &'static str;
    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|board| board.id() == id)
            .ok_or("expected mb3, meb1, mb5, vb4 or za1")
    }
}

/// 3H primary application slot, including the header.
pub const MB3_SLOT: slot_image::Layout = slot_image::Layout {
    slot_base: 0x0800_c000,
    vector_offset: 0x200,
    max_len: 0x34000,
    ram: 0x2000_0000..0x2004_0000,
};

impl Model {
    /// Supported models in build order, also the column order of the scenario table.
    pub const ALL: [Self; 5] = [Self::Mb3, Self::Meb1, Self::Mb5, Self::Vb4, Self::Za1];

    /// Stable model suffix, also the Cargo feature name.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Mb3 => "mb3",
            Self::Meb1 => "meb1",
            Self::Mb5 => "mb5",
            Self::Vb4 => "vb4",
            Self::Za1 => "za1",
        }
    }

    /// Reuse a platform only when its wiring, inputs and loader agree.
    #[must_use]
    pub const fn hardware(self) -> Hardware {
        match self {
            Self::Mb3 => Hardware::Mb3,
            Self::Meb1 => Hardware::Meb1,
            Self::Mb5 => Hardware::Mb5,
            Self::Vb4 => Hardware::Vb4,
            Self::Za1 => Hardware::Za1,
        }
    }

    /// See [Target::base].
    pub const fn base(self) -> u32 {
        Target::Oled(self).base()
    }
    /// See [Target::ram_bytes].
    pub const fn ram_bytes(self) -> u32 {
        Target::Oled(self).ram_bytes()
    }
    /// See [Target::payload_limit].
    pub const fn payload_limit(self) -> usize {
        Target::Oled(self).payload_limit()
    }
    /// See [Target::program_len].
    pub const fn program_len(self, used: usize) -> usize {
        Target::Oled(self).program_len(used)
    }
    /// See [Target::transfer_len].
    pub fn transfer_len(self, used: usize) -> Result<usize, Error> {
        Target::Oled(self).transfer_len(used)
    }
    /// See [Target::vector_offset].
    pub const fn vector_offset(self) -> usize {
        Target::Oled(self).vector_offset()
    }
    /// See [Target::seal].
    pub fn seal(self, image: &mut [u8], used: usize) -> Result<(), Error> {
        Target::Oled(self).seal(image, used)
    }
    /// See [Target::verify].
    pub fn verify(self, image: &[u8]) -> Result<&[u8], Error> {
        Target::Oled(self).verify(image)
    }
}

/// Firmware identity for the linker, packer and simulator. The panel runtime
/// is selected at build time. Release eligibility is decided independently.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    /// A board using the Embassy runtime.
    Oled(Model),
    /// A board using the polled Cortex-M0 runtime.
    Segments(SegmentBoard),
}

/// Segment panel pin maps. Both 3C revisions use the same calibration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SegmentBoard {
    /// 3C, combined power and mode key.
    Mb4,
    /// 3C, distinct keys.
    Mb4a,
    /// 4 Lite.
    Rmb1,
}

impl Target {
    /// Profiles with ARMv6-M startup and the short padded transfer.
    pub const SEGMENTS: [Self; 3] = [
        Self::Segments(SegmentBoard::Mb4),
        Self::Segments(SegmentBoard::Mb4a),
        Self::Segments(SegmentBoard::Rmb1),
    ];

    /// All packable controllers, including unqualified images.
    pub fn all() -> impl Iterator<Item = Self> {
        Model::ALL.into_iter().map(Self::Oled).chain(Self::SEGMENTS)
    }

    /// The Cargo feature, file stem and CortexSim product selector.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Oled(m) => m.id(),
            Self::Segments(SegmentBoard::Mb4) => "mb4",
            Self::Segments(SegmentBoard::Mb4a) => "mb4a",
            Self::Segments(SegmentBoard::Rmb1) => "rmb1",
        }
    }

    /// OLED-only peripheral definitions and boot protocols.
    pub const fn oled_hardware(self) -> Option<Hardware> {
        match self {
            Self::Oled(m) => Some(m.hardware()),
            Self::Segments(_) => None,
        }
    }

    /// Address of the first vector word in the MCU address space.
    pub const fn base(self) -> u32 {
        match self.oled_hardware() {
            Some(Hardware::Mb3) => MB3_SLOT.slot_base + MB3_SLOT.vector_offset,
            None => stm32f0_wiring::STOCK_APPLICATION_BASE,
            Some(Hardware::Za1) => 0x0800_2000,
            _ => 0x0800_8000,
        }
    }

    /// RAM of the linker scripts, not a physical chip ID.
    pub const fn ram_bytes(self) -> u32 {
        1024 * match self.oled_hardware() {
            Some(Hardware::Mb3) | Some(Hardware::Meb1) => 256,
            Some(Hardware::Mb5) | Some(Hardware::Vb4) => 48,
            Some(Hardware::Za1) => 64,
            None => 8,
        }
    }

    /// Size available for executable bytes in the observed transfer envelope.
    /// This does not establish a writable flash boundary on a physical board.
    pub const fn payload_limit(self) -> usize {
        match self.oled_hardware() {
            Some(Hardware::Mb3) => (MB3_SLOT.max_len - MB3_SLOT.vector_offset) as usize,
            Some(Hardware::Meb1) => 0x38000,
            Some(Hardware::Mb5) | Some(Hardware::Vb4) => 0x377fc,
            Some(Hardware::Za1) => 236_689,
            None => 56_316,
        }
    }

    /// Length of the executable region for a program of this size, padding
    /// included.
    #[must_use]
    pub const fn program_len(self, used: usize) -> usize {
        match self.oled_hardware() {
            Some(Hardware::Mb3) | Some(Hardware::Meb1) => used,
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
        Ok(match self.oled_hardware() {
            Some(Hardware::Mb3) => used + self.vector_offset(),
            Some(Hardware::Meb1) => used + 12,
            _ => self.payload_limit() + 6,
        })
    }

    /// Offset of the initial stack pointer within a transfer.
    pub const fn vector_offset(self) -> usize {
        match self.oled_hardware() {
            Some(Hardware::Mb3) => MB3_SLOT.vector_offset as usize,
            Some(Hardware::Meb1) => 8,
            _ => 0,
        }
    }

    /// Insert checksums into a prefilled envelope with the payload at
    /// [the model's offset](Self::vector_offset). Supply the unpadded length.
    pub fn seal(self, image: &mut [u8], used: usize) -> Result<(), Error> {
        if image.len() != self.transfer_len(used)? {
            return Err(Error::LengthMismatch);
        }
        if self.oled_hardware() == Some(Hardware::Mb3) {
            return slot_image::seal(image, &MB3_SLOT).map(|_| ());
        }
        let crc_pos = image.len() - 4;
        if self.oled_hardware() == Some(Hardware::Meb1) {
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
        if self.oled_hardware() == Some(Hardware::Mb3) {
            slot_image::verify(image, &MB3_SLOT)?;
            return Ok(&image[self.vector_offset()..]);
        }
        let used = match self.oled_hardware() {
            Some(Hardware::Meb1) if image.len() >= 8 => word(image, 4) as usize,
            Some(Hardware::Meb1) => return Err(Error::TooShort),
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
        let valid = match self.oled_hardware() {
            Some(Hardware::Meb1) => word(image, 0) == crc(data),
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
            let pair = (source.oled_hardware(), reader.oled_hardware());
            let same_format = pair.0 == pair.1
                || matches!(
                    pair,
                    (Some(Hardware::Mb5), Some(Hardware::Vb4))
                        | (Some(Hardware::Vb4), Some(Hardware::Mb5))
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
        let (used, stack, len) = match t.oled_hardware() {
            Some(Hardware::Mb3) => (0x1000, 0x2003_fff0_u32, 0x1200),
            Some(Hardware::Meb1) => (16, 0x2000_1000, 28),
            Some(Hardware::Mb5) | Some(Hardware::Vb4) => (16, 0x2000_1000, 227_330),
            None => (16, 0x2000_2000, 56_322),
            Some(Hardware::Za1) => (16, 0x2000_1000, 236_695),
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
            match t.oled_hardware() {
                Some(Hardware::Mb3) => {
                    assert_eq!(body, &bytes[start..]);
                    assert_eq!(word(&bytes, 4), 0x1200);
                }
                Some(Hardware::Meb1) => assert_eq!(word(&bytes, 4), 16),
                _ => assert!(body[used..].iter().all(|b| *b == 0xff)),
            }
            assert!(t.verify(&bytes[..n - 1]).is_err());
            assert_eq!(t.transfer_len(t.payload_limit() + 1), Err(Error::TooLong));
            bytes[start + 8] ^= 1;
            assert_eq!(t.verify(&bytes), Err(Error::CrcMismatch));
            if t.oled_hardware() == Some(Hardware::Mb3) {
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
