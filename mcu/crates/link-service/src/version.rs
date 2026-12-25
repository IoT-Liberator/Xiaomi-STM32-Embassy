//! The version of this firmware: as 91:5 spells it, and its build number. The applications make it
//! at the start.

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
