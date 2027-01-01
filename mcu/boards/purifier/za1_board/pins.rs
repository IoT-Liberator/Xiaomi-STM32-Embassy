//! Smartmi (za1) wiring. Shared initialization follows in `purifier-boards/src/init.rs`.
//! The notes in `drivers/buzzer/sequence.rs` use the timer below.
use super::{
    Level::High,
    idle::{af, latch},
    pinout::{board_catalogue, pinout},
};
use embassy_stm32::gpio::Pull;

pub(crate) const CONTACT_PULL: Pull = Pull::None;
pub(crate) const KEY_PULL: Pull = Pull::None;

pub use crate::resources::keys::Scanned as KeyInputs;
pub(crate) const HOST_BUFFER: usize = 512;
pub(crate) const FAN_START_HZ: u32 = 225;
pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) type Reserved = [embassy_stm32::gpio::Flex<'static>; 7];

include!("../za1_board.rs");
