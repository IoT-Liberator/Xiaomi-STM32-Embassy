//! All boards run the same deadline-driven supervisor on the interrupt executor.
//!
//! Auto starts at `purifier-core/src/controller.rs` (`Controller::demand_rpm`).
//! `purifier-runtime/src/cycle.rs` (`Cycle::step`) supplies the requested RPM to
//! `mb3/control.rs` or `Appliance::control` in `lib.rs`. `MotorLoop::pass` in
//! `purifier-core/src/motor.rs` decides whether to allow it. Only then does
//! `MotorIo::apply` reach the timer registers in purifier-boards/src:
//! - 3H: `mb3/mod.rs` (`MotorPort`) -> `board/mb3/fan_clock.rs` (`FanClock`).
//! - Boards with Ports: `motor/outputs.rs` (Port) -> `ports/mod.rs` (`Motor::drive`) -> `ports/fan.rs`.
use purifier_core::{
    motor::{MotorIo, MotorLoop, RpmSupervisor},
    profile::Rpm,
};

const STANDSTILL_QUIET_MS: u32 = 500;

pub async fn run(safety: RpmSupervisor, pulses: u32, port: impl MotorIo<Rpm>) -> ! {
    MotorLoop::new(safety, pulses, STANDSTILL_QUIET_MS)
        .run(port)
        .await
}

#[cfg(not(feature = "mb3"))]
mod outputs;
#[cfg(not(feature = "mb3"))]
pub use outputs::*;
