//! Fan timer output. The public motor handle in `resources/motor.rs` checks
//! interlocks before calling `FanDrive::apply` in `crates/purifier-core/src/fan.rs`.
//! The board map selects the encoding in `crates/profiles/src/motor.rs`.
//! Here `gated_timer.rs` binds the codec and writes the timer registers.
use purifier_core::fan::{Divider, FanDrive, FanHw};

mod gated_timer;
pub use gated_timer::emergency_stop;
pub(crate) use gated_timer::new;

pub(crate) type FanOutput = FanDrive<gated_timer::Fan, purifier_core::fan::RpmTimer>;
