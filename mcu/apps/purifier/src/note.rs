//! Record the active task in backup registers and expose the previous stop to the host.
pub(super) use purifier_boards::start::note_step as step;
pub(super) use purifier_core::boot::{
    step::{CLIMATE, CONTROL, DISPLAY, HOST, IDLE, INPUT, KEYS, STORAGE},
    why::{FAULT, PANIC},
};

pub(super) fn last() -> Option<(u8, u8)> {
    Some(purifier_boards::start::last_note())
}
