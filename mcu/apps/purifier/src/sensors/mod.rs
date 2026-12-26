//! The tasks that read the sensors: climate.rs on every model, with gas.rs on Smartmi, and
//! particles.rs on the 3H. stream.rs timestamps bytes on the other UARTs.
pub(crate) mod climate;
#[cfg(hardware = "za1")]
pub(crate) mod gas;
#[cfg(hardware = "mb3")]
pub(crate) mod particles;
#[cfg(not(hardware = "mb3"))]
pub(crate) mod stream;
