//! Device side of the stock MIIO UART.
//!
//! The MCU polls with `get_down` and answers the properties the ESP32 firmware
//! (<https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter>) maps, with the stock v17 grammar and
//! result codes so the stock ESP32 works too (`docs/protocols/miio/properties.md`).
//! Service 91 accepts explicit GET requests, including 91:5, before the probe.
//! Reading 91:1 turns on spontaneous extension reports (`docs/protocols/service-91/README.md`).
//!
//! No allocation. No function panics on input. A byte stream that is not MIIO is discarded
//! and does not change the [`DeviceState`] the caller supplies.
//! Follow GET from `line.rs` through `device/downlink.rs` to `wire_value.rs`.
//! For the 91:5 version source and a full exchange see `link-service/src/firmware_version.rs`
//! and `link-service/tests/service91.rs`.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "../tests/common/v17_fixture.rs"]
mod fixtures;
#[cfg(test)]
use crate as miio_device;

mod curve;
mod device;
pub use curve::{CurveRecord, CurveSlot};
mod line;
pub mod profile;
mod progress;
mod properties_v17;
pub mod range;
mod request;
mod result_code;
mod service91;
mod state;
mod text;
pub use text::Number;
mod wire_value;
pub use wire_value::WireValue;

pub use device::{CommissioningAnswer, Device, decode_service91_hex};
pub use line::{PropertyRequest, parse_network_reply, with_property_request};
pub use progress::UpdateProgress;
pub use request::{NetState, PendingRequest, PropertyWrite, WrittenValue};
pub use result_code::code;
pub use service91::{
    AIR_POLICY, CURVE_FIELDS, EXTENSION_SERVICE, EXTENSION_VERSION, FIRMWARE_VERSION_PIID,
    LastStop, PARTICLE_REPORT_IDS, ParticleWords, Service91, Service91Identity,
    access as service91_access, capabilities,
};
pub use state::{DeviceState, V17Values};
pub use wire_value::quoted_hex;

/// Bytes of text before the CR. Same limit as in the ESP32 firmware.
pub const LINE_MAX: usize = 511;
/// Largest complete protocol line, including CR. The optional LF is never emitted.
pub const LINE_BYTES: usize = LINE_MAX + 1;
/// The peer answers one command poll before the next request.
pub const RESPONSE_BURST: usize = 1;
/// `get_down` period for a host that has probed service 91, while no reply is outstanding.
pub const POLL_MS: u64 = 200;
/// Longest wait for a reply. The ESP32 firmware discards a partial line after the same time, so
/// a missing CR cannot stall polling.
pub const REPLY_MS: u64 = 1000;
/// Pause before an identity line (`model`, `ble_config`, `mcu_version`) is sent again after a
/// reply other than `ok`. The stock MCU repeats `model` at this cadence until it is acknowledged.
pub const IDENTITY_RETRY_MS: u64 = 300;
/// A host counts as extended until this long without an answer to `get_down` (`docs/protocols/service-91/README.md` §2).
pub const PEER_LOST_MS: u64 = 3000;
/// Sends of the commissioning request (`event_occured 91 1`) before it is given up.
pub const COMMISSION_TRIES: u8 = 3;
/// Shortest interval between two service 91 reports.
pub const SERVICE91_REPORT_MIN_MS: u64 = 200;
/// A report the host answered with `error` is not sent again before this.
pub const REPORT_RETRY_MS: u64 = 5_000;
/// A host with the extension reads 91:1 long before this.
pub const ORIGINAL_HOST_MS: u64 = 30_000;
/// A host that starts again leaves polls unanswered for at least this long.
const HOST_GAP_MS: u64 = 1000;
/// Sends of a `restore` before giving up without an `ok`.
pub const RESTORE_TRIES: u8 = 3;
/// Properties in one `get_properties` or `set_properties`: the stock MCU's loop limit (32).
pub const BATCH_MAX: usize = 32;
/// Events waiting for the ESP32's `ok`.
pub const EVENT_QUEUE: usize = 4;
/// Sends of one event before it is dropped without an `ok`.
pub const EVENT_TRIES: u8 = 3;
/// Bytes of quoted `set_properties` text, excluding quotes. A 91:43 diagnostic
/// request can fill this entire buffer with 48 bytes encoded as hex.
pub const TEXT_MAX: usize = 96;
/// First query after the start: `net`, then `time posix`. They go out between polls.
pub const QUERY_FIRST_MS: u64 = 5_000;
/// Period of the `time posix` query once the ESP32 gave a time.
pub const TIME_QUERY_MS: u64 = 3_600_000;
/// Retry of the `time posix` query while the ESP32 has no time.
pub const TIME_RETRY_MS: u64 = 1_000;
