//! The tasks that read the sensors: climate.rs on every model, with gas.rs on Smartmi, and
//! particles.rs on the 3H. The other models take particle bytes in runtime/poll.rs.
pub(crate) mod climate;
#[cfg(hardware = "za1")]
pub(crate) mod gas;
#[cfg(hardware = "mb3")]
pub(crate) mod particles;
