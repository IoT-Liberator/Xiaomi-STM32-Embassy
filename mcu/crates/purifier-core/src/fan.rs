//! Timer encoding and ordered, nonblocking fan/optional brake control.
use crate::{Drive, profile::Rpm};
use core::num::NonZeroU16;
/// Timer prescaler, auto-reload and channel 2 compare values.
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
        let ticks = u64::from(timer_hz).checked_add(hz / 2)?.checked_div(hz)?;
        if !(2..=u64::from(u32::MAX).saturating_add(1)).contains(&ticks) {
            return None;
        }
        Some(Self {
            psc: 0,
            arr: u32::try_from(ticks.checked_sub(1)?).ok()?,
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

/// Board parameters of the brake line.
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
/// Convert the requested speed to registers at the actuator boundary.
pub trait TimerCodec {
    /// A positive nominal speed, or an integer frequency for the legacy path.
    type Speed: Copy + Eq;
    /// Return None if the period cannot be represented.
    fn divider(&self, speed: Self::Speed) -> Option<Divider>;
}

/// 32-bit timer using the legacy rounded, integer-Hz command.
pub struct WholeHz<const HZ: u32>;
impl<const HZ: u32> TimerCodec for WholeHz<HZ> {
    type Speed = NonZeroU16;
    fn divider(&self, speed: NonZeroU16) -> Option<Divider> {
        Divider::for_hz(HZ, speed)
    }
}

/// Timing strategies independent of channel, polarity and physical stop policy.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RpmTimer {
    /// 32-bit rounded counter after truncating RPM to integer Hz.
    WholeHz32 {
        /// Timer input frequency.
        timer_hz: u32,
    },
    /// Floor the period directly in RPM units, retaining fractional Hz.
    Direct16 {
        /// Actual prescaler register value.
        psc: u16,
        /// Prescaled counter rate.
        counter_hz: u32,
    },
    /// Truncate to Hz first, then use a fixed period numerator and subtract
    /// one from the half-period compare. The numerator may intentionally
    /// differ from `timer_hz / (psc + 1)`.
    Truncated16 {
        /// Actual prescaler register value.
        psc: u16,
        /// Reference numerator used by the stock timing algorithm.
        numerator: u32,
    },
}

impl TimerCodec for RpmTimer {
    type Speed = Rpm;
    fn divider(&self, speed: Rpm) -> Option<Divider> {
        let (psc, ticks, ccr) = match *self {
            Self::WholeHz32 { timer_hz } => {
                return Divider::for_hz(timer_hz, NonZeroU16::new(speed.legacy_hz())?);
            }
            Self::Direct16 { psc, counter_hz } => {
                let ticks = counter_hz
                    .checked_mul(4)?
                    .checked_div(u32::from(speed.get()))?;
                (psc, ticks, ticks / 2)
            }
            Self::Truncated16 { psc, numerator } => {
                let ticks = numerator.checked_div(u32::from(speed.legacy_hz()))?;
                (psc, ticks, (ticks / 2).checked_sub(1)?)
            }
        };
        let arr = ticks.checked_sub(1)?;
        if ccr == 0 || arr > u32::from(u16::MAX) {
            return None;
        }
        Some(Divider { psc, arr, ccr })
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
    /// Assert the brake at stop. Separate from release for board fault injection.
    fn brake_assert(&mut self, level: Level) {
        self.brake_drive(level);
    }
}

/// Fan drive sequencing and applied state.
pub struct FanDrive<H: FanHw, C: TimerCodec> {
    codec: C,
    hw: H,
    policy: StopPolicy,
    current: Option<Drive<C::Speed>>,
}
impl<H: FanHw, C: TimerCodec> FanDrive<H, C> {
    /// Construct a drive and immediately apply stop.
    pub fn new(hw: H, policy: StopPolicy, codec: C) -> Self {
        let mut this = Self {
            hw,
            codec,
            policy,
            current: None,
        };
        this.apply(Drive::Stop);
        this
    }
    /// Apply a request and return the drive actually applied.
    pub fn apply(&mut self, drive: Drive<C::Speed>) -> Drive<C::Speed> {
        if self.current == Some(drive) {
            return drive;
        }
        self.hw.clock_stop();
        let divider = match (drive, self.policy) {
            (Drive::Run(speed), StopPolicy::ClockOnly | StopPolicy::ClockAndBrake(Some(_))) => {
                self.codec.divider(speed)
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
            if let StopPolicy::ClockAndBrake(Some(params)) = self.policy {
                self.hw.brake_assert(params.asserted);
            }
            Drive::Stop
        };
        self.current = Some(applied);
        applied
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
    extern crate std;
    use super::*;
    const FAN_TIMER_HZ: u32 = 56_000_000;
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
    fn new_and_repeated_stop_logs() {
        for policy in policies() {
            let mut d = FanDrive::new(Mock::default(), policy, WholeHz::<FAN_TIMER_HZ>);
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
            let mut d = FanDrive::new(Mock::default(), policy, WholeHz::<FAN_TIMER_HZ>);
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
            let mut d = FanDrive::new(Mock::default(), policy, WholeHz::<FAN_TIMER_HZ>);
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
            let mut d = FanDrive::new(Mock::default(), policy, WholeHz::<FAN_TIMER_HZ>);
            let mut brake = None;
            let mut running = false;
            let mut seed = 19_u32;
            for step in 0..10001 {
                if step != 0 {
                    d.hw.log.clear();
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let request = if seed.is_multiple_of(4) {
                        Drive::Stop
                    } else {
                        run(u16::try_from((seed >> 8) & 0xFFFF).unwrap().max(1))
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
