//! Slot handoff and exception handling before and after the executor starts.
//! For a host-requested return to the loader, follow runtime/update.rs.
//! Reset records live in boards/purifier-boards/src/boot/retained_state/.
//! The polled entry, vectors and motor latch are in runtime/cooperative/boot.rs.
mod fault;
pub(crate) use fault::hard_fault;

#[cfg(loader_entry = "call")]
pub(crate) mod slot_entry;
