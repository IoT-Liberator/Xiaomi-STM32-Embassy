//! Which part of the main loop runs and why it stopped, for `91:7` after a restart.
#[cfg(not(feature = "meb1"))]
pub(super) use purifier_core::boot::why::NO_HOST;
pub(super) use purifier_core::boot::{
    step::{CLIMATE, CONTROL, DISPLAY, HOST, IDLE, INPUT, KEYS, STORAGE},
    why::{FAULT, PANIC},
};
pub(super) use purifier_ports::start::note_step as step;

pub(super) fn last() -> Option<(u8, u8)> {
    Some(purifier_ports::start::last_note())
}
