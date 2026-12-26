//! Board scheduling. The 3H bootloader hands over with interrupts masked.
//! Boards with Ports give the application a single owner of the shared buses.
#[cfg(feature = "mb3")]
pub(crate) mod mb3;
#[cfg(not(feature = "mb3"))]
pub(crate) mod ports;
