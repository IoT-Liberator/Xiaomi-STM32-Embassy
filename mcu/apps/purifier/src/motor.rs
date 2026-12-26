//! All boards run the same deadline-driven supervisor on the interrupt executor.
//!
//! Auto starts at `purifier-core/src/controller.rs` (`Controller::demand_rpm`).
//! `purifier-runtime/src/cycle.rs` (`Cycle::step`) supplies the requested RPM to
//! `mb3/control.rs` or `Appliance::control` in `lib.rs`. `MotorLoop::pass` in
//! `purifier-core/src/motor.rs` decides whether to allow it. `MotorIo::apply` runs
//! through `mb3/mod.rs` or `motor/outputs.rs`. Both call `Motor::drive` in RPM and reach
//! `mcu/boards/purifier-boards/src/drivers/fan/gated_timer.rs` for timer writes.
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

pub(crate) fn feed(hardware: &mut purifier_boards::Motor) {
    if hardware.feed(
        #[cfg(feature = "mb3")]
        crate::mb3::fault::supervisor_deadline_missed,
    ) {
        crate::health::note_supervisor_pass();
    }
}
