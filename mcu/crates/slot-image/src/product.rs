//! Model, startup map and transfer format. The 3H loader keeps its slot header.
//! The other boards receive a transport envelope around the program.
use crate::{Error, crc, word};

/// Register a purifier (paths relative to mcu/). Each selector names one
/// product, pin map and image. UI is a peripheral choice within apps/purifier.
/// Keep future appliance families in separate applications.
///
/// # Every product
///
/// * Here add the variant, ALL column, id, parse error, RAM and payload limit.
///   Check base, vector offset, padding, transfer length, seal and verify.
///   `FromStr`, `apps/purifier/build.rs` and `xtask/src/board.rs` consume ALL or id.
/// * Match the selector in `apps/purifier/Cargo.toml` and
///   `boards/purifier-boards/Cargo.toml` (HAL chip, time driver, startup).
///   In `boards/purifier-boards/src/board/mod.rs` add it to SELECTED and
///   export its module as wiring. Declare `board/<id>.rs` like `board/mb5.rs`.
///   `pinout.rs` uses the profile token for MODEL, CLOCKS and MOTOR.
/// * In `crates/profiles/src/wire.rs` register the Product and its MIIO bindings.
///   Supply or reuse speeds in `lib.rs`. Match the pin map token in `motor.rs` and
///   `boards/purifier-boards/src/clocks/timing.rs`.
/// * In crates/product-inputs/src choose climate conversion in `lib.rs`, sensor
///   calibration in `particles.rs` and storage layout and fields in `nv.rs` and
///   `nv/settings.rs`. Check both decode and write paths, including wildcards.
/// * In `apps/purifier/src/model.rs` choose motor, voice, filter lifetime,
///   indicators, particle schedule and air treatment. Review `lib.rs` for startup,
///   reset and speed limits. Ports boards also select `storage.rs` counter slots
///   and `runtime/ports.rs` peripherals. For 3H, `runtime/mb3.rs` starts the
///   separate filter, sound, LED and sensor tasks in mb3/.
/// * Current UI builds require `crates/ui/src/keys/layout.rs` and `panel/product.rs`
///   (both match Model exhaustively). Select art in `runtime/ports.rs`.
///
/// # Worked scope for another board with the 4's wiring and loader
///
/// These are the firmware edits for a distinct selector reusing the 4's
/// speeds, timer and artwork. Reuse the existing implementations. Extend
/// each mb5 feature branch, including negated conditions, for the new id.
///
/// * crates/ — `slot-image/src/product.rs`, `profiles/src/{wire,motor}.rs`,
///   `product-inputs/src/{lib,particles,nv,nv/settings}.rs`,
///   `ui/src/{keys/layout,panel/product}.rs`.
/// * apps/purifier/ — `Cargo.toml`, `src/{model,lib,storage,motor/outputs,runtime/ports}.rs`.
/// * boards/purifier-boards/ — `Cargo.toml`, then under src/ add `board/<id>.rs`.
///   Edit `board/{mod,idle}.rs`, `clocks/{mod,timing}.rs`, `init.rs`,
///   `resources/{control,motor}.rs`, `drivers/{mod,io}.rs`, plus
///   `drivers/{contacts/interrupts,fan/gated_timer,lights/mod}.rs`.
///
/// # Other hardware and protocol choices
///
/// * For new drawings edit `crates/ui/assets/devices.py` and generate `art.rs`
///   via `crates/ui/assets/gen.py`. For the first panel-free board, separate
///   the panel dependency, task and pins in the application, the two manifests,
///   `init.rs` and resources/. Keep the same control and motor tasks.
/// * New data or actions may need `crates/profiles/src/tone.rs`,
///   `crates/miio-device/src/profile.rs` and `crates/link-service/src/host_link/write_models.rs`.
///   In apps/purifier/src review `health.rs` (only Elite may boot without
///   a host reply), `main.rs`, `runtime.rs` and `motor.rs` for task selection,
///   `motor/outputs.rs` for supply sequencing,
///   `storage/tag.rs` for RFID and `runtime/ports/{climate,keys}.rs` for inputs.
/// * In boards/purifier-boards/src check feature selections in `lib.rs`, `init.rs`,
///   `board/{idle,pinout}.rs`, `resources/{mod,control,motor,tasks}.rs` and
///   `clocks/{mod,crystal,timing}.rs`. Check the following drivers/ files even when
///   reusing a chip, since routes may be selected by a feature. Review
///   `io.rs` (UART/SPI), `i2c.rs` (recovery), `contacts/{mod,interrupts}.rs` (EXTI),
///   `fan/gated_timer.rs` (PWM pin), `deadline.rs` (TIM/SPI vectors), `sup_tick.rs`,
///   `critical.rs`, `debug_halt.rs` and `watchdog.rs`. Check `mod.rs`, `pwm.rs`,
///   `lights/mod.rs`, `buzzer/{mod,fixed,sequence}.rs`, `oled.rs` and `air_treatment.rs`
///   for fitted outputs. Avoid adding drivers for identical peripherals.
/// * Boot: `boot/mod.rs` selects reset and flash support (`start.rs`, `identity.rs`,
///   `flash.rs`), flag page (`loader.rs`), staged receive (`receive.rs`) or 3H slot
///   (`flash_map.rs`, `boot_attempt.rs`, `handoff.rs`, `update_entry.rs`). A different
///   map also affects the two `build.rs` files, memory.x and `xtask/src/product.rs`
///   vector count. A different CPU target affects `xtask/src/cargo.rs`.
///
/// # Coverage and distribution (repository root)
///
/// * Add host cases beside the affected crates, `mcu/apps/purifier/tests/replay.rs`,
///   `mcu/boards/purifier-boards/src/drivers/contacts/tests.rs` and
///   `mcu/boards/purifier-boards/check_elf.py`
///   expectations. Extend `mcu/xtask/src/sim.rs` suites and the batch matrix
///   in `.github/workflows/cortexsim.yml`. The pinned `CortexSim` dependency must
///   provide the board before its scenarios can run.
/// * In sim/cortexsim/tests add independent RAM, IRQ, bus, MIIO and Auto
///   expectations in `harness/profile.rs`. Review
///   `harness/{any_board,four_boards,three_h,image,run_ends}.rs` and the
///   applicable startup, loader,
///   `sensor_bus`, restart, `main_loop_timing` and
///   `four_boards` scenarios. Match `functions/main.rs` to the `docs/FUNCTIONS.md`
///   column in ALL order. Review `functions/{curve,keys_and_sound,outputs}.rs`
///   and `functions/{service_91,settings_and_readings,update_and_recovery}.rs`.
///   Review `sim/cortexsim/defects/*.patch` board lists.
/// * Update `README.md` and `docs/{BUILD_TARGETS,PURIFIER_PROFILES}.md`. Only
///   after physical qualification record `docs/UNITS.md` and review the release
///   allowlist in `mcu/xtask/src/release.rs` separately.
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

/// Compatibility name for existing packaging clients.
pub use Model as Target;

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
pub const MB3_SLOT: crate::Layout = crate::Layout {
    slot_base: 0x0800_c000,
    vector_offset: 0x200,
    max_len: 0x34000,
    ram: 0x2000_0000..0x2004_0000,
};

impl Model {
    /// Supported models in build order, also the column order in docs/FUNCTIONS.md.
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

    /// Address of the first vector word in the MCU address space.
    pub const fn base(self) -> u32 {
        match self {
            Self::Mb3 => MB3_SLOT.slot_base + MB3_SLOT.vector_offset,
            Self::Za1 => 0x0800_2000,
            _ => 0x0800_8000,
        }
    }

    /// RAM of the linker scripts, not a physical chip ID.
    pub const fn ram_bytes(self) -> u32 {
        1024 * match self {
            Self::Mb3 | Self::Meb1 => 256,
            Self::Mb5 | Self::Vb4 => 48,
            Self::Za1 => 64,
        }
    }

    /// Size available for executable bytes in the observed transfer envelope.
    /// This does not establish a writable flash boundary on a physical board.
    pub const fn payload_limit(self) -> usize {
        match self {
            Self::Mb3 => (MB3_SLOT.max_len - MB3_SLOT.vector_offset) as usize,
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
            Self::Mb3 | Self::Meb1 => used,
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
            Self::Mb3 => used + self.vector_offset(),
            Self::Meb1 => used + 12,
            _ => self.payload_limit() + 6,
        })
    }

    /// Offset of the initial stack pointer within a transfer.
    pub const fn vector_offset(self) -> usize {
        match self {
            Self::Mb3 => MB3_SLOT.vector_offset as usize,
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
        if self == Self::Mb3 {
            return crate::seal(image, &MB3_SLOT).map(|_| ());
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
        if self == Self::Mb3 {
            crate::verify(image, &MB3_SLOT)?;
            return Ok(&image[self.vector_offset()..]);
        }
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
    fn all_model_names_round_trip_and_select_the_right_3h_envelope() {
        for board in Model::ALL {
            assert_eq!(board.id().parse(), Ok(board));
        }
        assert!("".parse::<Model>().is_err());
        let board = Model::Mb3;
        let size = 0x1000;
        let mut bytes = vec![0xff; board.transfer_len(size).unwrap()];
        let start = board.vector_offset();
        bytes[start..start + 4].copy_from_slice(&0x2003_fff0u32.to_le_bytes());
        bytes[start + 4..start + 8].copy_from_slice(&(board.base() + 9).to_le_bytes());
        board.seal(&mut bytes, size).unwrap();
        assert_eq!(board.verify(&bytes).unwrap(), &bytes[start..]);
        assert_eq!(word(&bytes, 4), 0x1200);
        assert!(Model::Meb1.verify(&bytes).is_err());
        bytes[0x208] ^= 1;
        assert_eq!(board.verify(&bytes), Err(Error::CrcMismatch));
    }

    #[test]
    fn each_model_has_its_file_length_padding_and_checksums() {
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
    fn a_bad_stack_reset_or_length_is_refused_on_every_model() {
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
