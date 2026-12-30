//! Slot handoff and exception handling before and after the executor starts.
//! For a host-requested return to the loader, follow runtime/update.rs.
//! Reset records live in boards/purifier-boards/src/boot/retained_state/.
//! The polled entry, vectors and motor latch are in runtime/segments/boot.rs.
#[cfg(hardware = "mb3")]
pub(crate) mod fault;
#[cfg(hardware = "mb3")]
pub(crate) use fault::supervisor_deadline_missed;
#[cfg(not(hardware = "mb3"))]
pub(crate) fn supervisor_deadline_missed() -> ! {
    stop(purifier_core::boot::why::DEADLINE)
}
#[cfg(hardware = "mb3")]
pub(crate) mod slot_entry;
#[cfg(not(hardware = "mb3"))]
use crate::note;
#[cfg(not(hardware = "mb3"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    stop(note::PANIC)
}

#[cfg(not(hardware = "mb3"))]
#[cortex_m_rt::exception]
unsafe fn DefaultHandler(_irq: i16) {
    stop(note::FAULT)
}

/// Resets or stays stopped, see `purifier_boards::start`.
#[cfg(not(hardware = "mb3"))]
fn stop(why: u8) -> ! {
    purifier_boards::retained_state::fault(why)
}
