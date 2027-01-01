//! Xiaomi 4 (mb5) wiring. Shared initialization follows in `purifier-boards/src/init.rs`.
//! See `drivers/buzzer/sequence.rs` for notes and `drivers/air_treatment.rs`
//! for the ionizer. Lid and door both stop the drive in `drivers/contacts/interrupts.rs`.
use super::{
    Level::High,
    idle::{self, af, latch},
    pinout::pinout,
};
use embassy_stm32::{exti::TriggerEdge, gpio::Pull};

pub(crate) const RAIL_START: super::Level = High;
pub(crate) const SENSOR_START: super::Level = super::Level::Low;
pub(crate) const RFID_RESET_START: super::Level = super::Level::Low;
pub(crate) const CONTACT_PULL: Pull = Pull::Up;
pub(crate) const KEY_PULL: Pull = Pull::Up;
pub(crate) const KEY_EDGE: TriggerEdge = TriggerEdge::Falling;

pub(crate) use super::idle::PC13 as IONIZER;

pub use crate::resources::keys::Scanned as KeyInputs;
pub(crate) const KEY_LINE: crate::KeyLine = crate::KeyLine::ActiveLow;
pub(crate) const HOST_BUFFER: usize = 512;
pub(crate) const FAN_START_HZ: u32 = 225;
pub(crate) const FAN_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) const I2C_SLEW: embassy_stm32::gpio::Speed = embassy_stm32::gpio::Speed::Low;
pub(crate) type Reserved = [embassy_stm32::gpio::Flex<'static>; 10];

include!("routing.rs");
