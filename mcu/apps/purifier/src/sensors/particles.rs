//! Particle reception on OLED boards. Both paths use crates/drivers/pms/src/lib.rs
//! for framing and crates/purifier-runtime/src/fresh_readings.rs for expiration.
//! The 3H actively identifies its sensor and publishes timestamped readings,
//! including secondary observations, from particles/identified.rs.
//! The other UARTs use particles/buffered.rs to send
//! timestamped bytes to Appliance::particle_byte in lib.rs. Its parser is in
//! crates/product-inputs/src/particles.rs. Appliance::control holds the last
//! sample while the sensor sleeps. See sim/cortexsim/tests/particles.rs.
//! The segment panels use the same frame decoder from their CortexSim reset loop.
#[cfg(hardware = "mb3")]
mod identified;
#[cfg(hardware = "mb3")]
pub(crate) use identified::*;
#[cfg(not(hardware = "mb3"))]
mod buffered;
#[cfg(not(hardware = "mb3"))]
pub(crate) use buffered::{PARTICLES, particle_rx};
