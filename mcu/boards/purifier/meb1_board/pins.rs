//! Xiaomi Elite (meb1) wiring. Shared initialization follows in `purifier-boards/src/init.rs`.
//! PA0 enables the particle sensor. Its use as a recovery pulse is unqualified.
//! See particle_recovery_ms in ../lib.rs for the recovery policy.
//! See `drivers/buzzer/sequence.rs` for the separate chime strike and
//! `drivers/air_treatment.rs` for the plasma and UV outputs.
use super::{
    Level::{High, Low},
    idle::{af, latch},
    pinout::{board_catalogue, pinout},
};
use embassy_stm32::gpio::Pull;

pub(crate) const RAIL_START: super::Level = Low;
pub(crate) const CONTACT_PULL: Pull = Pull::Up;
pub(crate) const KEY_PULL: Pull = Pull::None;

pub(crate) use super::idle::{PA1 as CHIME_STRIKE, PB3 as UV, PC11 as PLASMA};

pub use crate::resources::keys::Scanned as KeyInputs;
pub(crate) const HOST_BUFFER: usize = 512;
pub(crate) const FAN_START_HZ: u32 = 225;
pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) type Reserved = [embassy_stm32::gpio::Flex<'static>; 15];

include!("../meb1_board.rs");
