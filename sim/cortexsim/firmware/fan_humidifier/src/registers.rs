//! GPIO and simulator mailbox for fan and humidifier scenarios.
pub use crate::stm32f030::{RCC, alternate_function, read, update, write};

/// Simulator mailbox after the SRAM vectors and retained reset notes.
pub const MAILBOX: u32 = 0x2000_0100;
pub const GPIO_B: u32 = 0x4800_0400;
