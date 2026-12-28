//! Hardware-independent purifier sensor services. Scheduling, logging, pins and
//! product policy belong to the application that instantiates these services.
//! The particle UART has its own driver in `crates/drivers/pms`. Its frame
//! and command state is shared by the OLED and polled receivers.
#![no_std]
#![forbid(unsafe_code)]

pub mod bus;
pub mod climate;
pub mod filter;
pub mod rfid;
