//! Test transport shared with tests/particle_diagnostics.rs. All offsets are
//! outside the reset vectors, the linked code and the stack. The host writes
//! ACTION last. The probe clears it only when the response is ready.
pub const PERMIT: u32 = 0x2000_0200;
pub const MARKER: u32 = u32::from_le_bytes(*b"PM91");
pub const PROFILE: u32 = PERMIT + 4;
pub const ACTION: u32 = PROFILE + 4;
pub const TIME_MS: u32 = ACTION + 4;
pub const ARG: u32 = TIME_MS + 4;
pub const LOCAL_UNTIL: u32 = ARG + 4;
pub const LENGTH: u32 = LOCAL_UNTIL + 4;
pub const BODY: u32 = LENGTH + 4;
pub const CAPACITY: usize = 60;

pub const BOOT: u32 = 1;
pub const GET: u32 = 2;
pub const SET: u32 = 3;
pub const RECEIVE: u32 = 4;
pub const POLL: u32 = 5;
pub const TRANSMITTED: u32 = 6;
