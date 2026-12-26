//! Purifier supervisor, fan and input tasks with a liveness log.

mod aqi_led;
mod beep;
mod button;
mod control;
pub(crate) mod fault;
mod filter;
use crate::health as healthy;
mod i2c1;
mod nv;
mod oled;
mod pm;
mod rfid;
mod startup;
use crate::status;
mod th;
mod touch;
use core::num::NonZeroU16;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering};

use embassy_executor::Spawner;
use embassy_stm32::{interrupt, interrupt::typelevel::Interrupt as _};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Timer};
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
static SUP_TICK: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Measured motor speed for the link: 0 = none yet, else the speed in rpm with bit 16 set.
pub(crate) static MOTOR_RPM: AtomicU32 = AtomicU32::new(0);
static MOTOR_EXECUTOR: embassy_executor::InterruptExecutor =
    embassy_executor::InterruptExecutor::new();
/// Level of the supervisor deadline interrupt: above the critical-section mask.
const DEADLINE_PRIORITY: interrupt::Priority = purifier_boards::critical::UNMASKED;

// Supervisor tick and deadline. This handler runs above the critical-section mask
// (`purifier_boards::critical`), so it must not use anything a critical section protects: the tick
// is passed on by pending the forwarder below, and a missed deadline never returns.
#[interrupt]
unsafe fn TIM4() {
    match purifier_boards::sup_tick::take_event() {
        purifier_boards::sup_tick::TickEvent::Tick => {
            cortex_m::peripheral::NVIC::pend(interrupt::SDIO);
        }
        purifier_boards::sup_tick::TickEvent::DeadlineMissed => {
            if purifier_boards::debug_halt::debugger_attached() {
                // A probe halted the core (debug_halt.rs); not a stalled supervisor.
                purifier_boards::sup_tick::recover_debug_halt();
            } else {
                fault::supervisor_deadline_missed();
            }
        }
        purifier_boards::sup_tick::TickEvent::None => {}
    }
}
// SDIO is unused on this board; its vector forwards the supervisor tick to the task, below the
// critical-section mask where signalling is allowed.
#[interrupt]
unsafe fn SDIO() {
    SUP_TICK.signal(());
}
// SPI4 is unused on this board and hosts the motor executor at P6.
#[interrupt]
unsafe fn SPI4() {
    // SAFETY: only this interrupt calls the executor callback.
    unsafe { MOTOR_EXECUTOR.on_interrupt() };
}
fn feed_deadline(tick: &mut purifier_boards::sup_tick::SupTick) {
    let fed = tick.feed();
    if fed.is_err() && purifier_boards::debug_halt::debugger_attached() {
        // A probe halted the core (debug_halt.rs); not a stalled supervisor.
        purifier_boards::sup_tick::recover_debug_halt();
    } else if fed.is_err() {
        fault::supervisor_deadline_missed();
    } else {
        healthy::note_supervisor_pass();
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
        SUP_TICK.wait().await;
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
#[embassy_executor::task]
async fn heartbeat() {
    let mut n = 0u32;
    loop {
        Timer::after(Duration::from_millis(500)).await;
        n = n.wrapping_add(1);
        defmt::info!("heartbeat {}", n);
    }
}

pub fn start(spawner: Spawner) {
    // SAFETY: first statement of `main`: RAM is initialised, no driver exists and interrupts
    // are still masked (see `startup`). They stay masked until the end of this function.
    unsafe { purifier_boards::handoff::select_runtime_vectors() };
    // A probe attach must not trip the supervisor deadline.
    purifier_boards::debug_halt::freeze_supervisor_timers_on_halt();
    RESET_CAUSE.store(purifier_boards::take_reset_cause(), Ordering::Relaxed);
    let board = purifier_boards::init();
    purifier_boards::watchdog::feed();
    let nv_image = cortex_m::singleton!(: [u8; eeprom_3h::SIZE] = [0xFF; eeprom_3h::SIZE])
        .expect("EEPROM image buffer taken once");
    defmt::info!(
        "purifier hello: v{} miio ext {}",
        env!("CARGO_PKG_VERSION"),
        link_service::EXTENSION_VERSION
    );
    spawner.spawn(healthy::healthy_task().expect("spawn healthy task"));
    // Lines without a driver keep their start-up level for the life of the firmware; dropping
    // them would float the pins.
    let purifier_boards::IdleLines {
        pm_ctl_a: pm_set,
        pm_ctl_b,
        rfid_reset,
        pb9,
    } = board.idle;
    core::mem::forget((pm_ctl_b, pb9));
    spawner.spawn(heartbeat().expect("spawn heartbeat task"));
    spawner.spawn(control::control_link_task(board.link_uart).expect("spawn control link task"));
    spawner.spawn(pm::pm_task(board.pm_uart, pm_set).expect("spawn PM task"));
    spawner.spawn(beep::beep_task(board.buzzer).expect("spawn beep task"));
    spawner.spawn(aqi_led::aqi_led_task(board.aqi_leds).expect("spawn AQI LED task"));
    spawner.spawn(oled::oled_task(board.oled).expect("spawn OLED task"));
    spawner.spawn(button::button_task(board.button).expect("spawn button task"));
    spawner.spawn(touch::touch_task(board.touch_i2c, board.touch_irq).expect("spawn touch task"));
    spawner.spawn(filter::filter_task().expect("spawn filter task"));
    spawner.spawn(i2c1::i2c1_task(board.th_i2c, nv_image, rfid_reset).expect("spawn I2C1 task"));
    // Interrupt levels. The HAL left the lines it enabled at the most urgent level; all lines
    // go below the critical-section mask first, then only the supervisor deadline is raised
    // above it: no critical section can hold off the fault stop (`purifier_boards::critical`).
    purifier_boards::critical::lower_all_interrupts();
    interrupt::typelevel::TIM4::set_priority(DEADLINE_PRIORITY);
    // The tick forwarder and the motor executor preempt everything except the deadline
    // and the edge and time-base interrupts that wake them (default level).
    interrupt::typelevel::SDIO::set_priority(interrupt::Priority::P5);
    interrupt::typelevel::SPI4::set_priority(interrupt::Priority::P6);
    // The link and sensor UART interrupts stay below the motor executor: no amount of
    // traffic can preempt or delay the supervisor.
    interrupt::typelevel::USART1::set_priority(interrupt::Priority::P7);
    interrupt::typelevel::USART6::set_priority(interrupt::Priority::P7);
    // The touch edge only wakes a thread-mode task; it stays below the motor executor.
    interrupt::typelevel::EXTI9_5::set_priority(interrupt::Priority::P7);
    // SAFETY: both lines have dedicated handlers and their levels are set.
    unsafe {
        cortex_m::peripheral::NVIC::unmask(interrupt::TIM4);
        cortex_m::peripheral::NVIC::unmask(interrupt::SDIO);
    }
    let motor = MOTOR_EXECUTOR.start(interrupt::SPI4);

    motor.spawn(
        supervisor_task(board.door, board.fan_clock, board.sup_tick)
            .expect("spawn supervisor task"),
    );
    // SAFETY: every driver exists and every interrupt line has its level; no critical section
    // is active. Nothing has run with interrupts unmasked since the bootloader's hand-off.
    unsafe { purifier_boards::critical::unmask() };
}
