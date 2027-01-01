//! Xiaomi 3H (mb3) wiring. Storage shares I2C1 with climate and RFID.
//! The touch controller has its own bus. TIM4 gates TIM5 via ITR2.
//! The buzzer task gates a single tone in `drivers/buzzer/fixed.rs`.
use super::pinout::pinout;
use embassy_stm32::{exti::TriggerEdge, gpio::Pull};
pub(crate) const SENSOR_START: super::Level = super::Level::High;
pub(crate) const RFID_RESET_START: super::Level = super::Level::High;
pub(crate) const CONTACT_PULL: Pull = Pull::None;
pub(crate) const KEY_PULL: Pull = Pull::None;
pub(crate) const KEY_EDGE: TriggerEdge = TriggerEdge::Rising;

pub use crate::resources::keys::DedicatedTouch as KeyInputs;
pub(crate) const KEY_LINE: crate::KeyLine = crate::KeyLine::DedicatedInterrupt;
pub(crate) const HOST_BUFFER: usize = 1024;
pub(crate) const FAN_START_HZ: u32 = 1000;
pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::VeryHigh;
pub(crate) const I2C_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Medium;
pub(crate) type Reserved = ();

include!("routing.rs");
