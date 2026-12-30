//! Installed firmware version (GET 91:5). Paths are relative to `mcu/`.
//!
//! At startup, `identity` in `apps/purifier/src/runtime/mod.rs` calls
//! `FwVersion::running`. On 3H it supplies the running slot metadata from
//! `boards/purifier-boards/src/boot/slot_identity.rs`. `slot_image::signed_version`
//! in `crates/slot-image/src/lib.rs` checks the MSIG fields and matching
//! lengths, then supplies all four version fields together. The ESP32 owns signature verification.
//!
//! With absent or invalid metadata and on boards whose loader discards the
//! header, the fallback uses Cargo's `CARGO_PKG_VERSION_*` environment values.
//! The link-service manifest inherits `workspace.package.version` from
//! `Cargo.toml`. `xtask/src/cargo.rs` sets `FIRMWARE_BUILD` on the Cargo process
//! to the first eight hex digits of HEAD when the index and tracked files are
//! clean. An empty, absent or invalid build value produces build zero.
//!
//! Both paths in `apps/purifier/src/miio/mod.rs` report the same fields.
//! The buffered reply takes them from `host_link/property_state.rs`. The
//! numeric adapter calls `running(None)` on demand. The factory handshake
//! has a separate, four-digit version token.
//!
//! `apps/purifier/tests/miio.rs` checks the complete exchange on all eight
//! profiles. `crates/link-service/tests/service91.rs` covers a matching,
//! inconsistent and absent header.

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

    /// 91:5 names the installed version. Only a loader retaining a signed
    /// header can override the version built into the application.
    #[must_use]
    pub const fn running(signed: Option<(u16, u16, u16, u32)>) -> Self {
        const BUILT: FwVersion = FwVersion {
            major: component(env!("CARGO_PKG_VERSION_MAJOR")),
            minor: component(env!("CARGO_PKG_VERSION_MINOR")),
            patch: component(env!("CARGO_PKG_VERSION_PATCH")),
            build: build(option_env!("FIRMWARE_BUILD")),
        };
        match signed {
            Some((major, minor, patch, build)) => Self {
                major,
                minor,
                patch,
                build,
            },
            None => BUILT,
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
