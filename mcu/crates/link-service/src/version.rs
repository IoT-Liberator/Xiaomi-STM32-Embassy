//! Installed version and build number for 91:5. At startup `FwVersion::running`
//! prefers the loader's signed header. Otherwise this crate inherits the
//! workspace version from `mcu/Cargo.toml`, and `xtask/src/cargo.rs` supplies
//! `FIRMWARE_BUILD`. `host_link/report_state.rs` passes the tuple to the GET
//! handler in `miio-device/src/service91.rs`.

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

/// The build number of 91:5 from `FIRMWARE_BUILD`, eight hex digits that xtask
/// takes from the commit. 0 without one.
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
