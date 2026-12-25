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
