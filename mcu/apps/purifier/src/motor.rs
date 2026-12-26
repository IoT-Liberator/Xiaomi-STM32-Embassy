//! All boards run the same deadline-driven supervisor on the interrupt executor.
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
