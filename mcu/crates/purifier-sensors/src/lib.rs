//! Hardware-independent purifier sensor services. Scheduling, logging, pins and
//! product policy belong to the application that instantiates these services.
#![no_std]
#![forbid(unsafe_code)]

pub mod bus;
pub mod climate;
pub mod filter;
pub mod pm;
pub mod rfid;
pub mod storage;
