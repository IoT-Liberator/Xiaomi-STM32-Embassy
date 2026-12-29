//! Sensor tasks for the OLED runtime. particles.rs selects the UART adapter.
pub(crate) mod climate;
#[cfg(any(hardware = "za1", hardware = "meb1"))]
pub(crate) mod gas;
pub(crate) mod particles;
