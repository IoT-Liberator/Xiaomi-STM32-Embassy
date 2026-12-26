//! Sans-I/O host link of the MCU: MIIO with our service 91 extension (`docs/MIIO_EXTENSIONS.md`).
//! For a GET start with `version.rs` (91:5) and `host_link/report_state.rs`.
//! The UART parser and reply encoder live in miio-device/src. See
//! `tests/service91.rs` for requests and exact replies through Front.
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
mod host_link;
mod modes_and_faults;
mod qr;
mod snapshot;
pub mod stock;
mod supervisor_word;
mod version;

pub use curve_state::{CurveOutput, CurveState, curve_state};
pub use host_link::{Front, IDENTIFY_MAX_S, Identity, LINE_OUT, MIIO_UPDATE_STOP_MAX_MS};
pub use miio_device::{Commission, EXTENSION_VERSION, LastStop, NetState};
pub use modes_and_faults::{fault, fault_mask, mode_code, mode_from_code};
pub use qr::{QrRequest, QrShow};
pub use snapshot::{FilterTag, Motor, Particles, Snapshot};
pub use stock::Stock;
pub use supervisor_word::{SupervisorLevels, status_word};
pub use version::{FwVersion, build};
