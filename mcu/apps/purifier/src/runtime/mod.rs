//! Buffered runtime. `ports.rs` gives each peripheral one owner. The control
//! task in `control.rs` runs the same pass as the polled entry in `cooperative/mod.rs`.
//! The latter binds pins and buses to the state in `../polling/mod.rs`.
//!
//! `identity` supplies the running version to `../miio/mod.rs` at startup.
//! For a host-requested update see `update.rs`. The loader's entry into
//! the 3H application is a separate path in `../boot/slot_entry.rs`.
use link_service::{FwVersion, Identity, LastStop};

// Only the queued session accepts a firmware handover. The timed OEM
// session owns its polling schedule, including acknowledgement of notices.
#[cfg(not(factory_hal))]
pub(crate) mod update;

#[cfg_attr(factory_hal, path = "radio/timed.rs")]
#[cfg_attr(not(factory_hal), path = "radio/queued.rs")]
mod radio;

/// Compile-time transport selection, shared by the radio and sensor workers.
pub(crate) const PORTS: purifier_profiles::transport::Ports = crate::MODEL.product().transport();

mod control;
pub(crate) mod ports;
pub(crate) mod shared_bus;

/// Image identity (91:4) follows the installed format in the board's
/// boot/identity.rs. Application version (91:5) always comes from
/// crates/link-service/src/firmware_version.rs, independently of the loader.
pub(crate) fn identity(cause: u8) -> Identity {
    Identity {
        fw: FwVersion::running(),
        image: purifier_boards::installed_image(),
        uid: Some(purifier_boards::unique_id()),
        last_stop: Some(LastStop {
            cause,
            note: Some(purifier_boards::retained_state::last_note()),
        }),
    }
}
