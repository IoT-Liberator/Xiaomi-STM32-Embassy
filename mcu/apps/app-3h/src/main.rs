//! Purifier supervisor, fan and input tasks with a liveness log.
#![no_std]
#![no_main]
mod aqi_led;
mod beep;
mod button;
mod control;
mod fault;
mod filter;
mod healthy;
mod i2c1;
mod nv;
mod oled;
mod pm;
mod rfid;
mod startup;
mod status;
mod th;
mod touch;
#[cfg(any(
    all(feature = "rtt", feature = "sim"),
    not(any(feature = "rtt", feature = "sim"))
))]
compile_error!("select exactly one of `rtt` and `sim`");
// `test_variant` is set by `build.rs` for every `mutant-*` and `sim-*` feature.
#[cfg(all(not(feature = "sim"), test_variant))]
compile_error!("simulation variants and mutants require sim");
use core::num::NonZeroU16;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering};
#[cfg(feature = "rtt")]
use defmt_rtt as _;
use embassy_executor::Spawner;
use embassy_stm32::{
    exti::ExtiInput, interrupt, interrupt::typelevel::Interrupt as _, mode::Async,
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Timer};
use purifier_core::{
    Door, Drive, Instant, MotorParams, Output, StallState, Supervisor,
    door::DoorFilter,
    motor::{MotorIo, MotorLoop},
};
pub(crate) static STANDSTILL: AtomicBool = AtomicBool::new(false);
pub(crate) static APPLIED_HZ: AtomicU16 = AtomicU16::new(0);
pub(crate) static DEMAND_HZ: AtomicU16 = AtomicU16::new(0);
/// MIIO 15:6, read from the reset flags at start.
pub(crate) static RESET_CAUSE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static SUP_TICK: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static TACH: AtomicU32 = AtomicU32::new(0);
/// Measured motor speed for the link: 0 = none yet, else the speed in rpm with bit 16 set.
pub(crate) static MOTOR_RPM: AtomicU32 = AtomicU32::new(0);
static MOTOR_EXECUTOR: embassy_executor::InterruptExecutor =
    embassy_executor::InterruptExecutor::new();
/// Level of the supervisor deadline interrupt: above the critical-section mask.
const DEADLINE_PRIORITY: interrupt::Priority = if cfg!(feature = "mutant-deadline-maskable") {
    board_3h::critical::MASKED_FROM
} else {
    board_3h::critical::UNMASKED
};

// Supervisor tick and deadline. This handler runs above the critical-section mask
// (`board_3h::critical`), so it must not use anything a critical section protects: the tick
// is passed on by pending the forwarder below, and a missed deadline never returns.
#[interrupt]
unsafe fn TIM4() {
    match board_3h::sup_tick::take_event() {
        board_3h::sup_tick::TickEvent::Tick => {
            #[cfg(feature = "mutant-deadline-fed-by-tick")]
            board_3h::sup_tick::feed_from_tick();
            cortex_m::peripheral::NVIC::pend(interrupt::SDIO);
        }
        board_3h::sup_tick::TickEvent::DeadlineMissed => {
            #[cfg(feature = "mutant-deadline-irq-ignored")]
            board_3h::sup_tick::ignore_deadline_irq();
            #[cfg(not(feature = "mutant-deadline-irq-ignored"))]
            if board_3h::debug_halt::debugger_attached() {
                // A probe halted the core (debug_halt.rs); not a stalled supervisor.
                board_3h::sup_tick::recover_debug_halt();
            } else {
                fault::supervisor_deadline_missed();
            }
        }
        board_3h::sup_tick::TickEvent::None => {}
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
fn feed_deadline(tick: &mut board_3h::sup_tick::SupTick) {
    let fed = tick.feed();
    if fed.is_err() && board_3h::debug_halt::debugger_attached() {
        // A probe halted the core (debug_halt.rs); not a stalled supervisor.
        board_3h::sup_tick::recover_debug_halt();
    } else if fed.is_err() {
        #[cfg(not(feature = "mutant-deadline-irq-ignored"))]
        fault::supervisor_deadline_missed();
    } else {
        healthy::note_supervisor_pass();
    }
}

#[embassy_executor::task]
async fn tach_task(mut tach: ExtiInput<'static, Async>) {
    loop {
        tach.wait_for_rising_edge().await;
        TACH.fetch_add(1, Ordering::Relaxed);
    }
}

fn motor_params() -> Option<MotorParams> {
    if cfg!(feature = "sim-params-unknown") {
        None
    } else {
        board_3h::motor_params().and_then(|p| MotorParams::new(p).ok())
    }
}

// Sample each EXTI edge arriving while the wait is armed and each dedicated TIM4 tick.
// A complete open pulse inside a re-arm gap (< 5 ms) can be missed; S1
// bounds reaction to the open state through the periodic poll.
/// Fan restart asked on the panel (fault screen, door closed, confirmed).
static CLEAR_FAULT: AtomicBool = AtomicBool::new(false);

/// Clear the motor fault latch at the supervisor's next step.
pub fn request_fault_clear() {
    CLEAR_FAULT.store(true, Ordering::Relaxed);
}

// Only the application owns the physical I/O, ISR wiring and fault injection.
// Pulse accounting, safety and deadline feed ordering live in MotorLoop.
struct MotorPort {
    door: ExtiInput<'static, Async>,
    filter: DoorFilter,
    fan: board_3h::fan_clock::FanClock,
    tick: board_3h::sup_tick::SupTick,
    previous: Option<Output>,
    mismatch_reported: bool,
}

impl MotorIo<NonZeroU16> for MotorPort {
    async fn wait(&mut self) -> Instant {
        embassy_futures::select::select(self.door.wait_for_any_edge(), SUP_TICK.wait()).await;
        #[cfg(feature = "sim-fault-inject")]
        if fault::SUPERVISOR_PANIC.swap(false, Ordering::Relaxed) {
            panic!("injected supervisor panic");
        }
        #[cfg(feature = "sim-fault-inject")]
        if fault::SUPERVISOR_STALL.swap(false, Ordering::Relaxed) {
            loop {
                core::hint::spin_loop();
            }
        }

        Instant::from_millis(embassy_time::Instant::now().as_millis())
    }

    fn door(&mut self, now: Instant) -> Door {
        let observed = self.filter.sample(now, self.door.is_high());
        if cfg!(feature = "mutant-door-ignored") {
            Door::Closed
        } else {
            observed
        }
    }

    fn pulses(&mut self) -> u32 {
        TACH.swap(0, Ordering::Relaxed)
    }

    fn measured(&mut self, rpm: u16) {
        MOTOR_RPM.store(u32::from(rpm) | 1 << 16, Ordering::Relaxed);
    }

    fn stall_pulses(&self, count: u32) -> u32 {
        if cfg!(feature = "mutant-tach-dropped") {
            0
        } else if cfg!(feature = "mutant-stall-ignored") {
            1
        } else {
            count
        }
    }

    fn requested(&self) -> Option<NonZeroU16> {
        NonZeroU16::new(DEMAND_HZ.load(Ordering::Relaxed))
    }

    fn take_clear(&mut self) -> bool {
        CLEAR_FAULT.swap(false, Ordering::Relaxed)
    }

    fn cleared(&mut self) {
        defmt::info!("motor: fault cleared from the panel");
    }

    fn apply(&mut self, observed: Door, out: Output) -> Drive {
        status::publish(status::levels(observed, out.stall));
        let applied = self.fan.apply(out.drive);
        APPLIED_HZ.store(
            match applied {
                Drive::Run(hz) => hz.get(),
                Drive::Stop => 0,
            },
            Ordering::Relaxed,
        );
        applied
    }

    fn report(&mut self, out: Output, applied: Drive, stopped: bool) {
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
                Drive::Run(hz) => hz.get(),
            };
            let stall = match out.stall {
                StallState::Healthy => 0u8,
                StallState::Backoff { .. } => 1,
                StallState::Latched => 2,
            };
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
    door: ExtiInput<'static, Async>,
    fan: board_3h::fan_clock::FanClock,
    tick: board_3h::sup_tick::SupTick,
) {
    let port = MotorPort {
        door,
        fan,
        tick,
        previous: None,
        mismatch_reported: false,
        filter: DoorFilter::new(
            board_3h::DOOR_CLOSE_STABLE_MS,
            board_3h::DOOR_MAX_SAMPLE_GAP_MS,
        ),
    };
    MotorLoop::new(
        Supervisor::new(motor_params()),
        board_3h::TACH_PULSES_PER_REV,
        board_3h::STANDSTILL_QUIET_MS,
    )
    .run(port)
    .await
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

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    // SAFETY: first statement of `main`: RAM is initialised, no driver exists and interrupts
    // are still masked (see `startup`). They stay masked until the end of this function.
    unsafe { board_3h::handoff::select_runtime_vectors() };
    // A probe attach must not trip the supervisor deadline (bench, 2026-12-04).
    #[cfg(not(feature = "sim"))]
    board_3h::debug_halt::freeze_supervisor_timers_on_halt();
    RESET_CAUSE.store(board_3h::take_reset_cause(), Ordering::Relaxed);
    let board = board_3h::init();
    let nv_image = cortex_m::singleton!(: [u8; eeprom_3h::SIZE] = [0xFF; eeprom_3h::SIZE])
        .expect("EEPROM image buffer taken once");
    #[cfg(feature = "sim-fault-inject")]
    spawner.spawn(fault::fault_inject_task().expect("spawn fault injection task"));
    defmt::info!(
        "app-3h hello: v{} miio ext {}",
        env!("CARGO_PKG_VERSION"),
        link_service::EXTENSION_VERSION
    );
    spawner.spawn(healthy::healthy_task().expect("spawn healthy task"));
    // Lines without a driver keep their start-up level for the life of the firmware; dropping
    // them would float the pins.
    let board_3h::IdleLines {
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
    // above it: no critical section can hold off the fault stop (`board_3h::critical`).
    board_3h::critical::lower_all_interrupts();
    interrupt::typelevel::TIM4::set_priority(DEADLINE_PRIORITY);
    // The tick forwarder and the motor executor preempt everything except the deadline
    // and the edge and time-base interrupts that wake them (default level).
    interrupt::typelevel::SDIO::set_priority(interrupt::Priority::P5);
    interrupt::typelevel::SPI4::set_priority(interrupt::Priority::P6);
    // The link and sensor UART interrupts stay below the motor executor: no amount of
    // traffic can preempt or delay the supervisor (S4, S5).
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
    motor.spawn(tach_task(board.tach).expect("spawn tach task"));
    motor.spawn(
        supervisor_task(board.door, board.fan_clock, board.sup_tick)
            .expect("spawn supervisor task"),
    );
    // SAFETY: every driver exists and every interrupt line has its level; no critical section
    // is active. Nothing has run with interrupts unmasked since the bootloader's hand-off.
    unsafe { cortex_m::interrupt::enable() };
}
