//! Smartmi (za1) wiring. Shared initialization follows in `purifier-boards/src/init.rs`.
//! The notes in `drivers/buzzer/sequence.rs` use the timer below.
//! The second sensor bus is configured in `drivers/i2c.rs`.
use super::{
    Level::High,
    idle::{af, latch},
    pinout::pinout,
};
use embassy_stm32::{exti::TriggerEdge, gpio::Pull};

pub(crate) const SENSOR_START: super::Level = super::Level::Low;
pub(crate) const RFID_RESET_START: super::Level = super::Level::Low;
pub(crate) const CONTACT_PULL: Pull = Pull::None;
pub(crate) const KEY_PULL: Pull = Pull::None;
pub(crate) const KEY_EDGE: TriggerEdge = TriggerEdge::Rising;

pub use crate::resources::keys::Scanned as KeyInputs;
pub(crate) const KEY_LINE: crate::KeyLine = crate::KeyLine::ActiveHigh;
pub(crate) const HOST_BUFFER: usize = 512;
pub(crate) const FAN_START_HZ: u32 = 225;
pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) const I2C_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) type Reserved = [embassy_stm32::gpio::Flex<'static>; 7];

include!("routing.rs");
