//! All boards run the same deadline-driven supervisor on the interrupt executor.
use purifier_core::{
    motor::{MotorIo, MotorLoop, RpmSupervisor},
    profile::Rpm,
};

pub async fn run(safety: RpmSupervisor, pulses: u32, port: impl MotorIo<Rpm>) -> ! {
    MotorLoop::new(safety, pulses, 500).run(port).await
}

#[cfg(not(feature = "mb3"))]
mod outputs;
#[cfg(not(feature = "mb3"))]
pub use outputs::*;
