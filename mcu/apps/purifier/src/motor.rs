//! Motor requests from Auto to the timer. Paths below start in mcu/.
//!
//! **3H hardware.** In boards/purifier-boards/src, `board/mb3.rs` selects
//! TIM5 CH2 and profile MB3. Its codec is in `crates/profiles/src/motor.rs`.
//!
//! **Request.** In crates/purifier-core/src, `controller.rs` selects Auto RPM
//! in `demand_rpm` using the band in `hz_speed_table.rs`. The curve and startup
//! hold are in `crates/purifier-runtime/src/cycle.rs`. Its sibling `curve_run.rs`
//! applies the curve to the minute mean. Here `mb3/control.rs`
//! publishes the result in `update_demand` and `mb3/mod.rs` supplies MotorPort.
//! Other boards use `lib.rs` and `motor/outputs.rs`.
//!
//! **Output.** All boards run `MotorLoop::pass` in `crates/purifier-core/src/motor.rs`.
//! The board's `resources/motor.rs` rechecks contacts in `Motor::drive`.
//! `crates/purifier-core/src/fan.rs` converts accepted RPM to a divider
//! (`profile.rs` defines `Rpm::whole_hz`). In the board crate
//! `drivers/fan/gated_timer.rs` writes PSC, ARR and CCR.
//!
//! Calibration data live in `crates/profiles/src/whole_hz.rs`. Tachometer
//! feedback is separate from the clock output (see `Motor::pulse_delta`).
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

#[cfg(not(hardware = "mb3"))]
mod outputs;
#[cfg(not(hardware = "mb3"))]
pub use outputs::*;

pub(crate) fn feed(hardware: &mut purifier_boards::Motor) {
    if hardware.feed(
        #[cfg(hardware = "mb3")]
        crate::mb3::fault::supervisor_deadline_missed,
    ) {
        crate::health::note_supervisor_pass();
    }
}
