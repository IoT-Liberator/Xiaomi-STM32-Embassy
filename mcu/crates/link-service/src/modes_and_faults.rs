//! The numbers that stand for the modes (2:5) and for the faults (91:3) on the wire. The link reads
//! and writes with them, the applications name faults by them.

use purifier_core::Mode;

use crate::Snapshot;

/// Modes 0/1/2/3 are Auto/Sleep/Favorite/Manual (MIIO 2:5).
#[must_use]
pub const fn mode_code(mode: Mode) -> u8 {
    match mode {
        Mode::Auto => 0,
        Mode::Sleep => 1,
        Mode::Favorite => 2,
        Mode::Manual => 3,
    }
}

/// The mode of a MIIO 2:5 code.
#[must_use]
pub const fn mode_from_code(code: i32) -> Option<Mode> {
    match code {
        0 => Some(Mode::Auto),
        1 => Some(Mode::Sleep),
        2 => Some(Mode::Favorite),
        3 => Some(Mode::Manual),
        _ => None,
    }
}

/// Fault codes of 91:3 (`MIIO_EXTENSIONS.md` §3).
pub mod fault {
    /// Stall retry backoff.
    pub const MOTOR_STALL: u16 = 1 << 0;
    /// Latched motor fault.
    pub const MOTOR_LATCHED: u16 = 1 << 1;
    /// Particle sensor silent.
    pub const PM_SENSOR: u16 = 1 << 2;
    /// Temperature/humidity sensor fault.
    pub const TH_SENSOR: u16 = 1 << 3;
    /// Settings EEPROM unreadable or not recognised.
    pub const NVM: u16 = 1 << 5;
}

/// The 91:3 mask of a snapshot.
#[must_use]
pub fn fault_mask(snap: &Snapshot) -> u16 {
    [
        (snap.stall_backoff, fault::MOTOR_STALL),
        (snap.latched, fault::MOTOR_LATCHED),
        (snap.pm_fault, fault::PM_SENSOR),
        (snap.th_fault, fault::TH_SENSOR),
        (snap.nvm_fault, fault::NVM),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .fold(0, |mask, (_, bit)| mask | bit)
}
