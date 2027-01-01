//! Radio identity and report timing for the 3C and 4 Lite controllers.
//! The schedules reproduce observations from the named stock applications.

/// Direct Favorite accepts a wider range than the Auto curve endpoints.
/// The radio and the final clock supervisor must use identical limits.
pub const DIRECT_FAVORITE_RPM: core::ops::RangeInclusive<i32> = 300..=2200;

/// How the host selects Favorite speed and addresses panel functions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PropertyLayout {
    /// Direct Favorite RPM and a separate display enable switch.
    DirectRpm,
    /// Indexed Favorite levels and numeric actions.
    Indexed,
}

/// Polling and report delays common to the direct RPM protocol.
pub mod direct {
    /// Time between clock requests.
    pub const CLOCK_INTERVAL_MS: u64 = 30_000;
    /// Clock reply timeout.
    pub const CLOCK_REPLY_MS: u64 = 100;
    /// Poll after a metadata response.
    pub const METADATA_POLL_MS: u64 = 80;
    /// Poll after sending a property report.
    pub const REPORT_POLL_MS: u64 = 60;
}

/// Early command polls and separate filter reports in the indexed protocol.
pub mod indexed {
    /// The first command poll precedes the identity exchange.
    pub const FIRST_POLL_MS: u64 = 50;
    /// Poll cadence during the identity delay.
    pub const EARLY_POLL_MS: u64 = 510;
    /// Delay for the Off report. Drive inhibition remains immediate.
    pub const POWER_OFF_REPORT_MS: u64 = 20;
    /// Separate filter fields from the first status report.
    pub const FILTER_DELAY_MS: u64 = 40;
    /// Repeat filter fields if a command poll overlaps this window.
    pub const FILTER_OVERLAP_MS: u64 = 60;
    /// Delay before repeating the filter group.
    pub const FILTER_REPEAT_MS: u64 = 240;
}

/// Radio parameters associated with a segmented-display purifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProtocolProfile {
    /// Numeric property addresses, value formats and supported actions.
    pub properties: PropertyLayout,
    /// Delay from controller startup to the identity exchange, in milliseconds.
    pub announce_ms: u64,
    /// Delay after a normal radio reply before the next command poll, in milliseconds.
    pub poll_ms: u64,
    /// Delay from a power request to its on-state radio notification, in milliseconds.
    pub power_on_report_ms: u64,
    /// First network check and interval between checks, in milliseconds.
    pub first_network_ms: u16,
    /// Time between network checks.
    pub network_interval_ms: u16,
    /// Delay and repeat interval for a two-part cloud snapshot, in ms.
    /// A single snapshot is sent immediately when this is absent.
    pub cloud_snapshot_ms: Option<(u16, u16)>,
    /// Ask the radio for its region before the first network check.
    pub request_country: bool,
    /// Duration of the startup PM placeholder in unsolicited reports, in milliseconds.
    pub report_warmup_ms: u64,
    /// Identity expected by the radio.
    pub radio_id: &'static str,
    /// BLE product and protocol version in the reference dialogue.
    pub ble: (u16, u16),
    /// MCU revision exercised in simulation.
    pub stock_version: &'static str,
}

#[cfg(product = "mb4")]
pub use crate::catalogue::mb4::protocol::PROFILE as MB4;
#[cfg(product = "mb4a")]
pub use crate::catalogue::mb4a::protocol::PROFILE as MB4A;
#[cfg(product = "rmb1")]
pub use crate::catalogue::rmb1::protocol::PROFILE as RMB1;
