//! Sans-I/O host link of the MCU: MIIO with our service 91 extension (`docs/protocols/service-91/README.md`).
//! For a GET start with `firmware_version.rs` (91:5) and `host_link/property_state.rs`.
//! The UART parser and reply encoder live in miio-device/src. See
//! `tests/service91.rs` for requests and exact replies through [`HostLink`].
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod curve_state;
mod curve_write;
pub use curve_write::{StartInterlock, apply_curve_write};
pub mod eeprom_values;
mod host_link;
pub use host_link::FactoryProperties;
mod identify;
pub use identify::{IDENTIFY_BLINK_MS, IDENTIFY_MAX_S, Identify};
mod firmware_version;
mod modes_and_faults;
mod qr;
mod snapshot;
mod supervisor_word;

pub use curve_state::{CurveState, curve_record, curve_state};
pub use eeprom_values::EepromValues;
pub use firmware_version::{FwVersion, build};
pub use host_link::{AirSession, HostLink, Identity, LINE_OUT, MIIO_UPDATE_STOP_MAX_MS};
pub use miio_device::{CommissioningAnswer, EXTENSION_VERSION, LastStop, NetState};
pub use modes_and_faults::{fault, fault_mask, mode_code, mode_from_code};
pub use purifier_core::SupervisorLevels;
pub use qr::{QrRequest, QrShow};
pub use snapshot::{FilterTag, MotorSpeeds, Particles, Snapshot};
pub use supervisor_word::status_word;
