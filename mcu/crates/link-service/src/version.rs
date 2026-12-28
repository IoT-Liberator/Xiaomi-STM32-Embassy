//! Installed firmware version (GET 91:5). Paths start in mcu/.
//!
//! After `get_down`, the host can ask `down get_properties 91 5`.
//! A slot reporting 2.3.4 with build 0xabcd produces
//! `result 91 5 0 "2.3.4+0000abcd"`. Each line ends with CR.
//! `get_version_uses_the_slot_before_the_workspace_and_build` in
//! `crates/link-service/tests/service91.rs` exercises both sources through
//! the parser and encoder with a matching, inconsistent or absent header.
//!
//! At startup each board calls identity in `apps/purifier/src/runtime.rs`.
//! On 3H, `boards/purifier-boards/src/boot/slot_identity.rs` reads the slot.
//! `signed_version` in `crates/slot-image/src/lib.rs` decodes its MSIG fields.
//! Both the version and the build come from that block together. Invalid
//! metadata or a mismatched payload length returns None. Other boards pass
//! None because the loader does not retain the header.
//! Without a matching block, `crates/link-service/Cargo.toml` inherits the version from
//! `mcu/Cargo.toml`. `xtask/src/cargo.rs` supplies `FIRMWARE_BUILD` from the first
//! eight hex digits of HEAD when tracked files are clean, otherwise an empty value.
//!
//! `HostLink::on_bytes` and `poll_tx` in host_link.rs drive the exchange.
//! On GET, `host_link/property_state.rs` puts the chosen fields in `Service91`.
//! In crates/miio-device/src, `line.rs` parses the request. In `device/receive.rs`,
//! `Wait::Down` admits a reply to the pending get_down poll. `device/downlink.rs`
//! queues it and writes the result (`accept_down`, `send_owed`, `lookup`). `service91.rs`
//! selects `WireValue::Version` and `wire_value.rs` prints the four components.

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
