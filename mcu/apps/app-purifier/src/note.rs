//! Which part of the main loop runs, for `91:7` after a restart. Only the 4 Pro
//! has registers that keep it.
/// Why it stopped. 3 is the motor deadline, noted by its interrupt.
pub(super) const PANIC: u8 = 1;
pub(super) const FAULT: u8 = 2;
#[cfg(feature = "stock-loader")]
pub(super) const NO_HOST: u8 = 4;

pub(super) const INPUT: u8 = 1;
pub(super) const KEYS: u8 = 2;
pub(super) const CONTROL: u8 = 3;
pub(super) const HOST: u8 = 4;
pub(super) const STORAGE: u8 = 5;
pub(super) const CLIMATE: u8 = 6;
pub(super) const DISPLAY: u8 = 7;
pub(super) const IDLE: u8 = 8;

#[cfg(feature = "vb4")]
pub(super) use purifier_ports::start::note_step as step;

#[cfg(not(feature = "vb4"))]
pub(super) const fn step(_: u8) {}

pub(super) fn last() -> Option<(u8, u8)> {
    #[cfg(feature = "vb4")]
    {
        Some(purifier_ports::start::last_note())
    }
    #[cfg(not(feature = "vb4"))]
    {
        None
    }
}
