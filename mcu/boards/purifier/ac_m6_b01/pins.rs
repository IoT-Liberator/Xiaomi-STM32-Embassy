//! HAL adapter for AC-M6-B01. The wiring is declared in ac_m6_b01.rs.
use super::pinout::{board_catalogue, pinout};
use embassy_stm32::gpio::Pull;
pub(crate) const CONTACT_PULL: Pull = Pull::None;
pub(crate) const KEY_PULL: Pull = Pull::None;

pub use crate::resources::keys::DedicatedTouch as KeyInputs;
pub(crate) const HOST_BUFFER: usize = 1024;
pub(crate) const FAN_START_HZ: u32 = 1000;
pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::VeryHigh;
pub(crate) type Reserved = ();

include!("../ac_m6_b01.rs");
