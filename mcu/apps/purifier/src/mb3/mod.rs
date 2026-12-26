//! 3H tasks and the MotorIo adapter. `runtime/mb3.rs` starts them.
//! `control.rs` publishes `DEMAND_RPM`. `MotorPort::apply` converts the approved
//! speed to whole Hz for `purifier-boards/src/drivers/fan/gated_timer.rs`.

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

use crate::{health, status};
use core::num::NonZeroU16;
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
    purifier_boards::on_deadline_interrupt(missed);
}

fn missed() {
    if purifier_boards::debug_halt::debugger_attached() {
        purifier_boards::sup_tick::recover_debug_halt();
    } else {
        fault::supervisor_deadline_missed();
    }
}

fn feed_deadline(tick: &mut purifier_boards::sup_tick::SupTick) {
    if tick.feed().is_err() {
        missed();
    } else {
        health::note_supervisor_pass();
    }
}

fn motor_params() -> Option<MotorParams> {
    MotorParams::new(purifier_boards::motor_params()).ok()
}

/// Fan restart asked on the panel (fault screen, door closed, confirmed).
static CLEAR_FAULT: AtomicBool = AtomicBool::new(false);

/// Clear the motor fault latch at the supervisor's next step.
pub fn request_fault_clear() {
    CLEAR_FAULT.store(true, Ordering::Relaxed);
}

// Only the application owns the physical I/O, ISR wiring and fault injection.
// Pulse accounting, safety and deadline feed ordering live in MotorLoop.
struct MotorPort {
    door: purifier_boards::DoorInput,
    filter: DoorFilter,
    fan: purifier_boards::fan_clock::FanClock,
    tick: purifier_boards::sup_tick::SupTick,
    previous: Option<Output<Rpm>>,
    mismatch_reported: bool,
}

impl MotorIo<Rpm> for MotorPort {
    /// The contact interrupt stops the clock and retains short openings.
    async fn wait(&mut self) -> Instant {
        purifier_boards::wait_for_tick().await;
        Instant::from_millis(embassy_time::Instant::now().as_millis())
    }

    fn door(&mut self, now: Instant) -> Door {
        self.filter.sample(now, self.door.is_high())
    }

    fn pulses(&mut self) -> u32 {
        purifier_boards::take_pulses()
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
        let clock = match out.drive {
            Drive::Run(rpm) => NonZeroU16::new(rpm.whole_hz()).map_or(Drive::Stop, Drive::Run),
            Drive::Stop => Drive::Stop,
        };
        let applied = self.fan.apply(clock);
        APPLIED_HZ.store(
            match applied {
                Drive::Run(hz) => hz.get(),
                Drive::Stop => 0,
            },
            Ordering::Relaxed,
        );
        match applied {
            Drive::Stop => Drive::Stop,
            Drive::Run(_) => out.drive,
        }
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
        feed_deadline(&mut self.tick);
    }
}

#[embassy_executor::task]
async fn supervisor_task(
    door: purifier_boards::DoorInput,
    fan: purifier_boards::fan_clock::FanClock,
    tick: purifier_boards::sup_tick::SupTick,
) {
    let port = MotorPort {
        door,
        fan,
        tick,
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
pub(crate) fn start_motor(
    door: purifier_boards::DoorInput,
    fan: purifier_boards::fan_clock::FanClock,
    tick: purifier_boards::sup_tick::SupTick,
) {
    let motor = purifier_boards::start_motor_executor();
    motor.spawn(supervisor_task(door, fan, tick).expect("spawn supervisor task"));
}
