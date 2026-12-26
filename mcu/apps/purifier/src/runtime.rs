//! Board scheduling. The 3H loader enters with interrupts enabled.
//! In `boot/slot_entry.rs`, the first instruction of `__early_reset` masks them.
//! ports.rs hands each bus to one owner. control.rs receives sensor events
//! during restore. poll.rs consumes task events after the settings prefix is restored.
//! Both schedules call identity here once before serving MIIO requests.
//! Firmware updates flow in the opposite direction. `runtime/update.rs`
//! selects the transfer protocol after the shared MIIO request.
use link_service::{FwVersion, Identity, LastStop};

pub(crate) mod update;

#[cfg(hardware = "mb3")]
mod control;
#[cfg(not(hardware = "mb3"))]
mod poll;
pub(crate) mod ports;
pub(crate) mod shared_bus;

/// The installed image (91:4), version (91:5), chip ID and previous stop.
/// Only the 3H keeps the signed header in the running application's slot.
/// See `boards/purifier-boards/src/boot/update_entry.rs` and
/// `crates/link-service/src/version.rs` for the decoder and build fallback.
pub(crate) fn identity(cause: u8) -> Identity {
    #[cfg(hardware = "mb3")]
    let (version, image, note) = (
        purifier_boards::update_entry::running_version(),
        purifier_boards::update_entry::running_slot(),
        Some(purifier_boards::boot_attempt::last_note()),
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
