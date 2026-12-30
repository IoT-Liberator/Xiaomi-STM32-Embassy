//! Buffered runtime. `ports.rs` gives each peripheral one owner. The control
//! task in `control.rs` runs the same pass as the polled entry in `segments/mod.rs`.
//! The latter binds pins and buses to the state in `../polling/mod.rs`.
//!
//! `identity` supplies the running version to `../miio/mod.rs` at startup.
//! For a host-requested update see `update.rs`. The loader's entry into
//! the 3H application is a separate path in `../boot/slot_entry.rs`.
use link_service::{FwVersion, Identity, LastStop};

pub(crate) mod update;

mod control;
pub(crate) mod ports;
pub(crate) mod shared_bus;

/// The installed image (91:4), version (91:5), chip ID and previous stop.
/// Only the 3H keeps the signed header in the running application's slot.
/// Under `mcu/`, `boards/purifier-boards/src/boot/slot_identity.rs` reads
/// the slot, `crates/slot-image/src/lib.rs` decodes the version and
/// `crates/link-service/src/firmware_version.rs` supplies the build fallback.
pub(crate) fn identity(cause: u8) -> Identity {
    #[cfg(hardware = "mb3")]
    let (version, image, note) = (
        purifier_boards::slot_identity::running_version(),
        purifier_boards::slot_identity::running_slot(),
        Some(purifier_boards::retained_state::last_note()),
    );
    #[cfg(not(hardware = "mb3"))]
    let (version, image, note) = (
        None,
        Some(purifier_boards::program(crate::MODEL)),
        crate::note::last(),
    );
    Identity {
        fw: FwVersion::running(version),
        image,
        uid: Some(purifier_boards::unique_id()),
        last_stop: Some(LastStop { cause, note }),
    }
}
