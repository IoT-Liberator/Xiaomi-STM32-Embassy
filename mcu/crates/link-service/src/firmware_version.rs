//! Application version (MIIO GET 91:5). Paths are relative to mcu/.
//!
//! Both adapters in apps/purifier/src/miio/mod.rs use FwVersion::running().
//! The buffered path gets it from runtime/mod.rs through host_link/property_state.rs.
//! The numeric path reads it on demand. The factory handshake separately uses
//! the four digits required by its protocol.
//!
//! Cargo supplies the version from workspace.package.version in Cargo.toml.
//! xtask/src/cargo.rs sets FIRMWARE_BUILD to the first eight hex digits of HEAD
//! for a clean tracked tree. Missing or invalid input yields build zero.
//! The transfer header identifies the package to the updater. It cannot change
//! the version of the compiled application.
//!
//! apps/purifier/tests/miio.rs checks requests on all eight profiles. The
//! packed slot test in sim/cortexsim/tests/update/slot_flag.rs also changes
//! the package metadata and checks 91:4, 91:5 and the handshake.

/// Firmware version, as 91:5 spells it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FwVersion {
    /// Major.
    pub major: u16,
    /// Minor.
    pub minor: u16,
    /// Patch.
    pub patch: u16,
    /// Build.
    pub build: u32,
}

// Fail at compile time if a workspace version cannot fit in 91:5.
const fn component(text: &str) -> u16 {
    let Ok(value) = u16::from_str_radix(text, 10) else {
        unreachable!()
    };
    value
}

impl FwVersion {
    /// The four fields of MIIO property 91:5 in wire order.
    #[must_use]
    pub const fn fields(self) -> (u16, u16, u16, u32) {
        (self.major, self.minor, self.patch, self.build)
    }

    /// Version and source revision compiled into this application.
    #[must_use]
    pub const fn running() -> Self {
        Self {
            major: component(env!("CARGO_PKG_VERSION_MAJOR")),
            minor: component(env!("CARGO_PKG_VERSION_MINOR")),
            patch: component(env!("CARGO_PKG_VERSION_PATCH")),
            build: build(option_env!("FIRMWARE_BUILD")),
        }
    }
}

/// Parse `FIRMWARE_BUILD` as a hexadecimal u32. xtask supplies eight digits
/// from the commit. Missing, malformed or overflowing values yield zero.
#[must_use]
pub const fn build(hex: Option<&str>) -> u32 {
    let Some(text) = hex else { return 0 };
    match u32::from_str_radix(text, 16) {
        Ok(number) => number,
        Err(_) => 0,
    }
}

/// Four digits for `mcu_version`: minor and patch, each capped at 99. The ESP32 firmware keeps
/// four characters and does not use the number for control.
pub(crate) fn version_digits(fw: FwVersion) -> [u8; 4] {
    let (minor_hi, minor_lo) = two_digits(fw.minor);
    let (patch_hi, patch_lo) = two_digits(fw.patch);
    [minor_hi, minor_lo, patch_hi, patch_lo]
}

fn two_digits(value: u16) -> (u8, u8) {
    let value = value.min(99);
    let tens = value.checked_div(10).unwrap_or(0);
    let ones = value.checked_rem(10).unwrap_or(0);
    (
        b'0'.saturating_add(u8::try_from(tens).unwrap_or(0)),
        b'0'.saturating_add(u8::try_from(ones).unwrap_or(0)),
    )
}
