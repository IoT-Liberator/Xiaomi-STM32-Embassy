//! Sensor tasks for the OLED runtime. particles.rs selects the UART adapter.
pub(crate) mod climate;
#[cfg(sgp30)]
pub(crate) mod gas;
pub(crate) mod particles;
