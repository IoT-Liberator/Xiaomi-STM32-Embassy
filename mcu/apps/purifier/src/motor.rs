//! Motor requests from Auto to the timer. Paths below start in mcu/.
//!
//! 1. `crates/purifier-core/src/controller.rs` selects Auto RPM in `demand_rpm`.
//!    For 3H, `hz_speed_table.rs` chooses the calibrated band. The factory table
//!    comes from `crates/profiles/src/whole_hz.rs`. `crates/purifier-runtime/src/cycle.rs`
//!    applies the optional curve and holds the request until settings are ready.
//! 2. In this application `mb3/control.rs` publishes `DEMAND_RPM`. `mb3/mod.rs`
//!    supplies the `MotorIo` adapter. Other boards use `lib.rs` and `motor/outputs.rs`.
//!    All run `MotorLoop::pass` in `crates/purifier-core/src/motor.rs` on an interrupt.
//! 3. In boards/purifier-boards/src, `resources/motor.rs` rechecks contacts in
//!    `Motor::drive`. `board/mb3.rs` selects TIM5 CH2 and profile MB3. `board/pinout.rs`
//!    binds MOTOR to `crates/profiles/src/motor.rs`, which selects `WholeHz32`.
//! 4. `FanDrive::apply` in `crates/purifier-core/src/fan.rs` converts the accepted
//!    RPM into a divider (`profile.rs` defines `Rpm::whole_hz`). In the board crate
//!    `drivers/fan/gated_timer.rs` binds the codec and writes PSC, ARR and CCR.
//!    The tachometer counts feedback separately. See `pulse_delta` in `resources/motor.rs`.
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
