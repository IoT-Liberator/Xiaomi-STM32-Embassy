//! 3H tasks and the `MotorIo` adapter. `runtime/mb3.rs` starts them.
//! `control.rs` publishes `DEMAND_RPM`. `MotorPort::apply` passes RPM to
//! the shared `Motor::drive`. The timer profile quantizes them to whole Hz.
//! The last interlock is in `boards/purifier-boards/src/resources/motor.rs`.
//!
//! **Stall recovery.** `MotorPort::report` saves the latch in retained RAM.
//! `boot/boot_attempt.rs` preserves it across warm resets. `supervisor_task`
//! restores it before the first motor pass.
//!
//! In crates/ui/src/keys, `panel/release.rs` arms the restart on release.
//! Only the next Touch press within the window emits `Effect::RestartFan`
//! (`Panel::press` in `panel.rs`). `oled.rs` sends it to `control.rs`.
//! `apply_panel` calls `request_fault_clear` here. `MotorLoop::pass` consumes
//! the request and rechecks the interlocks before applying any drive.

pub(crate) mod aqi_led;
pub(crate) mod beep;
pub(crate) mod button;
pub(crate) mod control;
pub(crate) mod fault;
pub(crate) mod filter;
pub(crate) mod i2c1;
mod nv;
pub(crate) mod oled;
pub(crate) mod pm;
mod rfid;
mod startup;
mod th;
pub(crate) mod touch;

use crate::status;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering};

use embassy_stm32::interrupt;

use purifier_core::{
    Door, Drive, Instant, MotorParams, Output, StallState,
    door::DoorFilter,
    motor::{MotorIo, RpmSupervisor},
    profile::Rpm,
};
pub(crate) static STANDSTILL: AtomicBool = AtomicBool::new(false);
pub(crate) static APPLIED_HZ: AtomicU16 = AtomicU16::new(0);
pub(crate) static DEMAND_RPM: AtomicU16 = AtomicU16::new(0);
/// MIIO 15:6, read from the reset flags at start.
pub(crate) static RESET_CAUSE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// Measured motor speed for the link: 0 = none yet, else the speed in rpm with bit 16 set.
pub(crate) static MOTOR_RPM: AtomicU32 = AtomicU32::new(0);

#[interrupt]
fn TIM4() {
    purifier_boards::on_deadline_interrupt(fault::supervisor_deadline_missed);
}

fn motor_params() -> Option<MotorParams> {
    MotorParams::new(purifier_boards::motor_params()).ok()
}

/// One pending local confirmation. Clearing the fault never bypasses the door interlock.
static CLEAR_FAULT: AtomicBool = AtomicBool::new(false);

/// Clear the motor fault latch at the supervisor's next step.
pub fn request_fault_clear() {
    CLEAR_FAULT.store(true, Ordering::Relaxed);
}

// Only demand, panel state and reporting belong to this task adapter.
struct MotorPort {
    hardware: purifier_boards::Motor,
    filter: DoorFilter,
    previous: Option<Output<Rpm>>,
    mismatch_reported: bool,
}

impl MotorIo<Rpm> for MotorPort {
    /// The contact interrupt stops the clock and retains short openings.
    async fn wait(&mut self) -> Instant {
        self.hardware.wait().await;
        Instant::from_millis(embassy_time::Instant::now().as_millis())
    }

    fn door(&mut self, now: Instant) -> Door {
        self.filter.sample(now, self.hardware.interlocks() != 0)
    }

    fn pulses(&mut self) -> u32 {
        self.hardware.pulse_delta()
    }

    fn measured(&mut self, rpm: u16) {
        MOTOR_RPM.store(u32::from(rpm) | 1 << 16, Ordering::Relaxed);
    }

    fn requested(&self) -> Option<Rpm> {
        Rpm::new(DEMAND_RPM.load(Ordering::Relaxed))
    }

    fn take_clear(&mut self) -> bool {
        CLEAR_FAULT.swap(false, Ordering::Relaxed)
    }

    fn cleared(&mut self) {
        defmt::info!("motor: fault cleared from the panel");
    }

    fn apply(&mut self, observed: Door, out: Output<Rpm>) -> Drive<Rpm> {
        status::publish(status::levels(observed, out.stall));
        let speed = match out.drive {
            Drive::Run(rpm) => Some(rpm),
            Drive::Stop => None,
        };
        let applied = self.hardware.drive(speed);
        APPLIED_HZ.store(
            match applied {
                Drive::Run(rpm) => rpm.whole_hz(),
                Drive::Stop => 0,
            },
            Ordering::Relaxed,
        );
        applied
    }

    fn report(&mut self, out: Output<Rpm>, applied: Drive<Rpm>, stopped: bool) {
        if STANDSTILL.swap(stopped, Ordering::Relaxed) != stopped {
            status::wake();
        }
        if applied != out.drive && !self.mismatch_reported {
            defmt::error!("motor: requested drive could not be applied");
        }
        self.mismatch_reported = applied != out.drive;
        if self.previous != Some(out) {
            let hz = match out.drive {
                Drive::Stop => 0,
                Drive::Run(rpm) => rpm.whole_hz(),
            };
            let stall = match out.stall {
                StallState::Healthy => 0u8,
                StallState::Backoff { .. } => 1,
                StallState::Latched => 2,
            };
            purifier_boards::boot_attempt::note_latch(out.stall == StallState::Latched);
            defmt::info!(
                "motor: hz={} inhibit={} stall={}",
                hz,
                out.inhibit.bits(),
                stall
            );
            self.previous = Some(out);
        }
    }

    fn feed(&mut self) {
        crate::motor::feed(&mut self.hardware);
    }
}

#[embassy_executor::task]
async fn supervisor_task(hardware: purifier_boards::Motor) {
    let port = MotorPort {
        hardware,
        previous: None,
        mismatch_reported: false,
        filter: DoorFilter::new(
            purifier_boards::DOOR_CLOSE_STABLE_MS,
            purifier_boards::DOOR_MAX_SAMPLE_GAP_MS,
        ),
    };
    let mut supervisor = RpmSupervisor::from_clock(motor_params());
    if purifier_boards::boot_attempt::was_latched() {
        supervisor.latch();
    }
    crate::motor::run(supervisor, purifier_boards::TACH_PULSES_PER_REV, port).await
}

/// Start the motor on SPI4 after the HAL has enabled all peripheral interrupts.
pub(crate) fn start_motor(hardware: purifier_boards::Motor) {
    let motor = purifier_boards::start_motor_executor();
    motor.spawn(supervisor_task(hardware).expect("spawn supervisor task"));
}
