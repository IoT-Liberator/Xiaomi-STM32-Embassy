//! Particle reception on the OLED boards.
//!
//! `particles/identified.rs` receives complete frames on the 3H through
//! `Receiver::receive` in `crates/purifier-sensors/src/pm.rs`. It timestamps
//! frame completion and drops a partial frame on any reported UART error.
//! `particles/buffered.rs` queues timestamped bytes and reported UART errors
//! in arrival order for `runtime/control.rs`. `Appliance::particle_byte` in
//! `lib.rs` uses the timestamp of the byte that completes the frame.
//! Follow `Particles::push` in `crates/product-inputs/src/particles.rs` to the
//! shared frame parser in `crates/drivers/pms/src/lib.rs`.
//!
//! `PM_STALE_MS` in `crates/purifier-core/src/freshness.rs` sets the five-second
//! lifetime from frame completion. `crates/purifier-runtime/src/fresh_readings.rs`
//! tracks PM2.5 age. `Appliance::control` can retain PM2.5 for radio reporting
//! across planned sensor sleep and wake-up. The Auto curve and coarse index
//! use the original acquisition times. See `sim/cortexsim/tests/particles.rs`
//! for frame recovery and `tests/replay.rs` in this app for reporting and age.
#[cfg(hardware = "mb3")]
mod identified;
#[cfg(hardware = "mb3")]
pub(crate) use identified::*;
#[cfg(not(hardware = "mb3"))]
mod buffered;
#[cfg(not(hardware = "mb3"))]
pub(crate) use buffered::{PARTICLES, ParticleInput, particle_rx};
