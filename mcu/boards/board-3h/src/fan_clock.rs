//! Fan clock and optional brake sequencing. PC2 polarity remains unverified.
use core::num::NonZeroU16;

/// TIM5 kernel clock (APB1 timers). Keep in sync with the Renode platform.
pub const FAN_TIMER_HZ: u32 = crate::clocks::APB1_TIMER_HZ;

/// TIM5 prescaler, auto-reload and channel 2 compare values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Divider {
    /// Prescaler register.
    pub psc: u16,
    /// Auto-reload register.
    pub arr: u32,
    /// Compare register.
    pub ccr: u32,
}
impl Divider {
    /// Round to the nearest timer tick, requiring at least two ticks per period.
    #[must_use]
    pub fn for_hz(timer_hz: u32, hz: NonZeroU16) -> Option<Self> {
        let hz = u64::from(hz.get());
        let ticks = (u64::from(timer_hz) + hz / 2) / hz;
        if !(2..=u64::from(u32::MAX) + 1).contains(&ticks) {
            return None;
        }
        Some(Self {
            psc: 0,
            arr: u32::try_from(ticks - 1).ok()?,
            ccr: u32::try_from(ticks / 2).ok()?,
        })
    }
}

/// Electrical level of the brake line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Low electrical level.
    Low,
    /// High electrical level.
    High,
}

/// Board parameters of the brake line (PC2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrakeParams {
    /// Level that brakes; the opposite level releases.
    pub asserted: Level,
}

/// What stop means on this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopPolicy {
    /// Stop the clock; the brake line is never driven.
    ClockOnly,
    /// Stop the clock, then assert the brake. Unknown level prevents running (S7).
    ClockAndBrake(Option<BrakeParams>),
}
impl StopPolicy {
    /// Select the configured stop policy.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(feature = "fan-brake") {
            Self::ClockAndBrake(brake_params())
        } else {
            Self::ClockOnly
        }
    }
}

/// Brake parameters, unknown on real hardware until bench verification.
#[must_use]
pub const fn brake_params() -> Option<BrakeParams> {
    #[cfg(feature = "sim")]
    {
        Some(sim_brake_params())
    }
    #[cfg(not(feature = "sim"))]
    {
        None
    }
}

// Simulation-only placeholder: v17 leaves PC2 low at init, then high when the
// motor clock runs [V]. Bench WP-0.4 decides its actual role and polarity.
#[cfg(any(feature = "sim", test))]
const fn sim_brake_params() -> BrakeParams {
    BrakeParams {
        asserted: Level::Low,
    }
}

/// Raw outputs of the fan drive. Implementations must not block.
pub trait FanHw {
    /// Stop the clock.
    fn clock_stop(&mut self);
    /// Start the clock with the given divider.
    fn clock_start(&mut self, divider: Divider);
    /// Drive the brake line; called only when brake parameters are known.
    fn brake_drive(&mut self, level: Level);
}

/// Fan drive sequencing and applied state.
pub struct FanDrive<H: FanHw> {
    hw: H,
    policy: StopPolicy,
    current: Option<purifier_core::Drive>,
}
impl<H: FanHw> FanDrive<H> {
    /// Construct a drive and immediately apply stop.
    pub fn new(hw: H, policy: StopPolicy) -> Self {
        let mut this = Self {
            hw,
            policy,
            current: None,
        };
        this.apply(purifier_core::Drive::Stop);
        this
    }
    /// Apply a request and return the drive actually applied.
    pub fn apply(&mut self, drive: purifier_core::Drive) -> purifier_core::Drive {
        use purifier_core::Drive;
        if self.current == Some(drive) {
            return drive;
        }
        self.hw.clock_stop();
        let divider = match (drive, self.policy) {
            (Drive::Run(hz), StopPolicy::ClockOnly | StopPolicy::ClockAndBrake(Some(_))) => {
                Divider::for_hz(FAN_TIMER_HZ, hz)
            }
            _ => None,
        };
        let applied = if let Some(divider) = divider {
            if let StopPolicy::ClockAndBrake(Some(params)) = self.policy {
                let released = match params.asserted {
                    Level::Low => Level::High,
                    Level::High => Level::Low,
                };
                self.hw.brake_drive(released);
            }
            self.hw.clock_start(divider);
            drive
        } else {
            #[cfg(not(feature = "mutant-brake-not-asserted"))]
            if let StopPolicy::ClockAndBrake(Some(params)) = self.policy {
                self.hw.brake_drive(params.asserted);
            }
            Drive::Stop
        };
        self.current = Some(applied);
        applied
    }
}

#[cfg(feature = "hal")]
fn stop_timer() {
    let tim = embassy_stm32::pac::TIM5;
    tim.ccer().modify(|w| w.set_cce(1, false));
    tim.cr1().modify(|w| w.set_cen(false));
}

/// Stop TIM5 channel 2, then assert the brake if its level is known.
///
/// The caller must mask interrupts (or be in HardFault) and must never return
/// to code that could call `apply` again.
#[cfg(feature = "hal")]
pub fn emergency_stop() {
    stop_timer();
    #[cfg(all(feature = "fan-brake", not(feature = "mutant-brake-not-asserted")))]
    if let Some(params) = brake_params() {
        embassy_stm32::pac::GPIOC
            .bsrr()
            .write(|w| match params.asserted {
                Level::High => w.set_bs(2, true),
                Level::Low => w.set_br(2, true),
            });
    }
}

#[cfg(feature = "hal")]
struct Tim5Hw {
    pwm: embassy_stm32::timer::simple_pwm::SimplePwm<'static, embassy_stm32::peripherals::TIM5>,
    #[cfg(feature = "fan-brake")]
    brake: Option<embassy_stm32::gpio::Output<'static>>,
}
#[cfg(feature = "hal")]
impl FanHw for Tim5Hw {
    fn clock_stop(&mut self) {
        stop_timer();
    }
    fn clock_start(&mut self, divider: Divider) {
        let tim = embassy_stm32::pac::TIM5;
        tim.psc().write_value(divider.psc);
        tim.arr().write_value(divider.arr);
        tim.ccr(1).write_value(divider.ccr);
        tim.egr().write(|w| w.set_ug(true));
        self.pwm.ch2().enable();
        tim.cr1().modify(|w| w.set_cen(true));
    }
    fn brake_drive(&mut self, level: Level) {
        #[cfg(feature = "fan-brake")]
        if let Some(brake) = &mut self.brake {
            brake.set_level(match level {
                Level::Low => embassy_stm32::gpio::Level::Low,
                Level::High => embassy_stm32::gpio::Level::High,
            });
        }
        #[cfg(not(feature = "fan-brake"))]
        let _ = level;
    }
}

/// TIM5 channel 2 fan clock and optional PC2 brake.
#[cfg(feature = "hal")]
pub struct FanClock {
    drive: FanDrive<Tim5Hw>,
}
#[cfg(feature = "hal")]
impl FanClock {
    /// Configure PA1 AF2 and take exclusive ownership of TIM5 and optional PC2.
    pub fn new(
        tim: embassy_stm32::Peri<'static, embassy_stm32::peripherals::TIM5>,
        pin: embassy_stm32::Peri<'static, embassy_stm32::peripherals::PA1>,
        #[cfg(feature = "fan-brake")] brake: embassy_stm32::Peri<
            'static,
            embassy_stm32::peripherals::PC2,
        >,
    ) -> Self {
        use embassy_stm32::{
            gpio::OutputType,
            time::Hertz,
            timer::{
                low_level::CountingMode,
                simple_pwm::{PwmPin, SimplePwm},
            },
        };
        #[cfg(feature = "fan-brake")]
        let brake = brake_params().map(|params| {
            embassy_stm32::gpio::Output::new(
                brake,
                match params.asserted {
                    Level::Low => embassy_stm32::gpio::Level::Low,
                    Level::High => embassy_stm32::gpio::Level::High,
                },
                embassy_stm32::gpio::Speed::Low,
            )
        });
        let pwm = SimplePwm::new(
            tim,
            None,
            Some(PwmPin::new(pin, OutputType::PushPull)),
            None,
            None,
            Hertz(1000),
            CountingMode::EdgeAlignedUp,
        );
        // TIM5 counts only while TIM4's TRGO (ITR2 on TIM5, RM0402) is high, that is while the
        // supervisor deadline timer is counting; [V] verify the trigger routing on hardware.
        #[cfg(not(feature = "mutant-deadline-ungated"))]
        embassy_stm32::pac::TIM5.smcr().write(|w| {
            use embassy_stm32::pac::timer::vals::{Sms, Ts};
            w.set_ts(Ts::ITR2);
            w.set_sms(Sms::GATED_MODE);
        });
        Self {
            drive: FanDrive::new(
                Tim5Hw {
                    pwm,
                    #[cfg(feature = "fan-brake")]
                    brake,
                },
                StopPolicy::current(),
            ),
        }
    }
    /// Apply the supervisor drive, without restarting an unchanged waveform.
    pub fn apply(&mut self, drive: purifier_core::Drive) -> purifier_core::Drive {
        self.drive.apply(drive)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use purifier_core::Drive;
    use std::{vec, vec::Vec};
    #[derive(Debug, PartialEq, Eq)]
    enum Call {
        Stop,
        Start(Divider),
        Brake(Level),
    }
    #[derive(Default)]
    struct Mock {
        log: Vec<Call>,
    }
    impl FanHw for Mock {
        fn clock_stop(&mut self) {
            self.log.push(Call::Stop);
        }
        fn clock_start(&mut self, d: Divider) {
            self.log.push(Call::Start(d));
        }
        fn brake_drive(&mut self, l: Level) {
            self.log.push(Call::Brake(l));
        }
    }
    fn run(hz: u16) -> Drive {
        Drive::Run(NonZeroU16::new(hz).unwrap())
    }
    fn divider(hz: u16) -> Divider {
        Divider::for_hz(FAN_TIMER_HZ, NonZeroU16::new(hz).unwrap()).unwrap()
    }
    fn policies() -> [StopPolicy; 4] {
        [
            StopPolicy::ClockOnly,
            StopPolicy::ClockAndBrake(None),
            StopPolicy::ClockAndBrake(Some(BrakeParams {
                asserted: Level::Low,
            })),
            StopPolicy::ClockAndBrake(Some(BrakeParams {
                asserted: Level::High,
            })),
        ]
    }
    fn release(level: Level) -> Level {
        match level {
            Level::Low => Level::High,
            Level::High => Level::Low,
        }
    }
    #[test]
    fn simulation_brake_placeholder_is_low() {
        assert_eq!(sim_brake_params().asserted, Level::Low);
    }
    #[test]
    fn new_and_repeated_stop_logs() {
        for policy in policies() {
            let mut d = FanDrive::new(Mock::default(), policy);
            let expected = match policy {
                StopPolicy::ClockAndBrake(Some(p)) => vec![Call::Stop, Call::Brake(p.asserted)],
                _ => vec![Call::Stop],
            };
            assert_eq!(d.hw.log, expected);
            d.hw.log.clear();
            assert_eq!(d.apply(Drive::Stop), Drive::Stop);
            assert_eq!(d.hw.log, []);
        }
    }
    #[test]
    fn stop_to_run_logs() {
        for policy in policies() {
            let mut d = FanDrive::new(Mock::default(), policy);
            d.hw.log.clear();
            let applied = d.apply(run(100));
            let expected = match policy {
                StopPolicy::ClockOnly => vec![Call::Stop, Call::Start(divider(100))],
                StopPolicy::ClockAndBrake(None) => vec![Call::Stop],
                StopPolicy::ClockAndBrake(Some(p)) => vec![
                    Call::Stop,
                    Call::Brake(release(p.asserted)),
                    Call::Start(divider(100)),
                ],
            };
            assert_eq!(
                applied,
                if policy == StopPolicy::ClockAndBrake(None) {
                    Drive::Stop
                } else {
                    run(100)
                }
            );
            assert_eq!(d.hw.log, expected);
        }
    }
    #[test]
    fn running_transitions_logs() {
        for policy in policies()
            .into_iter()
            .filter(|p| *p != StopPolicy::ClockAndBrake(None))
        {
            let mut d = FanDrive::new(Mock::default(), policy);
            d.apply(run(100));
            d.hw.log.clear();
            assert_eq!(d.apply(run(100)), run(100));
            assert_eq!(d.hw.log, []);
            assert_eq!(d.apply(run(200)), run(200));
            let expected = match policy {
                StopPolicy::ClockAndBrake(Some(p)) => vec![
                    Call::Stop,
                    Call::Brake(release(p.asserted)),
                    Call::Start(divider(200)),
                ],
                _ => vec![Call::Stop, Call::Start(divider(200))],
            };
            assert_eq!(d.hw.log, expected);
            d.hw.log.clear();
            assert_eq!(d.apply(Drive::Stop), Drive::Stop);
            let expected = match policy {
                StopPolicy::ClockAndBrake(Some(p)) => vec![Call::Stop, Call::Brake(p.asserted)],
                _ => vec![Call::Stop],
            };
            assert_eq!(d.hw.log, expected);
        }
    }
    #[test]
    fn mock_log_sequences_preserve_invariant() {
        for policy in policies() {
            let mut d = FanDrive::new(Mock::default(), policy);
            let mut brake = None;
            let mut running = false;
            let mut seed = 19_u32;
            for step in 0..10001 {
                if step != 0 {
                    d.hw.log.clear();
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let request = if seed & 3 == 0 {
                        Drive::Stop
                    } else {
                        run(((seed >> 8) as u16).max(1))
                    };
                    let applied = d.apply(request);
                    if policy == StopPolicy::ClockAndBrake(None) {
                        assert_eq!(applied, Drive::Stop);
                    }
                    if let StopPolicy::ClockAndBrake(Some(p)) = policy
                        && applied == Drive::Stop
                        && !d.hw.log.is_empty()
                    {
                        assert!(d.hw.log.ends_with(&[Call::Stop, Call::Brake(p.asserted)]));
                    }
                }
                for call in &d.hw.log {
                    match call {
                        Call::Stop => running = false,
                        Call::Start(_) => {
                            assert_ne!(policy, StopPolicy::ClockAndBrake(None));
                            if let StopPolicy::ClockAndBrake(Some(p)) = policy {
                                assert_eq!(brake, Some(release(p.asserted)));
                            }
                            running = true;
                        }
                        Call::Brake(level) => {
                            assert!(matches!(policy, StopPolicy::ClockAndBrake(Some(_))));
                            brake = Some(*level);
                        }
                    }
                    if let StopPolicy::ClockAndBrake(Some(p)) = policy {
                        assert!(!running || brake == Some(release(p.asserted)));
                    }
                }
            }
        }
    }
    #[test]
    fn divider_and_placeholder() {
        assert!(Divider::for_hz(1, NonZeroU16::MIN).is_none());
        assert!(Divider::for_hz(0, NonZeroU16::MIN).is_none());
        for hz in 1..=u16::MAX {
            let hz = NonZeroU16::new(hz).unwrap();
            let d = Divider::for_hz(FAN_TIMER_HZ, hz).unwrap();
            let ticks = u64::from(d.arr) + 1;
            assert!(
                (ticks * u64::from(hz.get())).abs_diff(u64::from(FAN_TIMER_HZ))
                    <= u64::from(hz.get())
            );
            assert!(ticks.abs_diff(u64::from(d.ccr) * 2) <= 1);
        }
    }
}
