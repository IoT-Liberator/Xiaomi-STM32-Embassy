//! Timer encoding and ordered, nonblocking fan control.
//! For the full Auto path start at `mcu/apps/purifier/src/motor/mod.rs`.
//! Under `mcu/boards/purifier-boards/src/`, `resources/motor.rs` calls apply
//! and `drivers/fan/gated_timer.rs` implements `FanHw`. The codec comes from
//! `mcu/crates/profiles/src/motor.rs`.
use crate::{Drive, profile::Rpm};
use core::num::NonZeroU16;
/// Raw outputs of the fan drive. Implementations must not block.
pub trait FanHw {
    /// Stop the clock.
    fn clock_stop(&mut self);
    /// Start the clock with the given divider.
    fn clock_start(&mut self, divider: Divider);
}

/// Fan drive sequencing and applied state.
pub struct FanDrive<H: FanHw, C: TimerCodec> {
    codec: C,
    hw: H,
    current: Option<Drive<C::Speed>>,
}
impl<H: FanHw, C: TimerCodec> FanDrive<H, C> {
    /// Construct a drive and immediately apply stop.
    pub fn new(hw: H, codec: C) -> Self {
        let mut this = Self {
            hw,
            codec,
            current: None,
        };
        this.apply(Drive::Stop);
        this
    }
    /// Apply a request and return the drive actually applied.
    pub fn apply(&mut self, drive: Drive<C::Speed>) -> Drive<C::Speed> {
        match (self.current, drive) {
            (Some(Drive::Stop), Drive::Stop) => return drive,
            (Some(Drive::Run(old)), Drive::Run(new)) if self.codec.same_output(old, new) => {
                return drive;
            }
            _ => {}
        }
        self.hw.clock_stop();
        let divider = match drive {
            Drive::Run(speed) => self.codec.divider(speed),
            Drive::Stop => None,
        };
        let applied = if let Some(divider) = divider {
            self.hw.clock_start(divider);
            drive
        } else {
            Drive::Stop
        };
        self.current = Some(applied);
        applied
    }
}

/// Timer prescaler, auto-reload and channel compare values.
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

/// Convert the requested speed to registers at the actuator boundary.
pub trait TimerCodec {
    /// A positive nominal speed, or a frequency in whole Hz.
    type Speed: Copy + Eq;
    /// Reuse identical requests. `WholeHz32` also coalesces requests in the same Hz.
    fn same_output(&self, a: Self::Speed, b: Self::Speed) -> bool {
        a == b
    }
    /// Return None if the period cannot be represented.
    fn divider(&self, speed: Self::Speed) -> Option<Divider>;
}

/// 32-bit timer for whole Hz, rounded to its nearest tick.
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
    /// 32-bit timer clocked directly at the kernel frequency. Round to the
    /// nearest timer tick after reducing the setpoint to a whole Hz.
    /// On the 3H, 1600 RPM requests 400 Hz. At 56 MHz that is 140000 ticks,
    /// with PSC = 0, ARR = 139999 and CCR = 70000.
    WholeHz32 {
        /// Timer frequency without a prescaler.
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
    fn same_output(&self, a: Rpm, b: Rpm) -> bool {
        match self {
            Self::WholeHz32 { .. } => a.whole_hz() == b.whole_hz(),
            _ => a == b,
        }
    }
    fn divider(&self, speed: Rpm) -> Option<Divider> {
        let (psc, ticks, ccr) = match *self {
            Self::WholeHz32 { timer_hz } => {
                return Divider::for_hz(timer_hz, NonZeroU16::new(speed.whole_hz())?);
            }
            Self::Direct16 { psc, counter_hz } => {
                let ticks = counter_hz
                    .checked_mul(u32::from(Rpm::RPM_PER_HZ))?
                    .checked_div(u32::from(speed.get()))?;
                (psc, ticks, ticks / 2)
            }
            Self::Truncated16 { psc, numerator } => {
                let ticks = numerator.checked_div(u32::from(speed.whole_hz()))?;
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
    extern crate std;
    use super::*;
    const FAN_TIMER_HZ: u32 = 56_000_000;
    use std::vec::Vec;
    #[derive(Debug, PartialEq, Eq)]
    enum Call {
        Stop,
        Start(Divider),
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
    }
    fn run(hz: u16) -> Drive {
        Drive::Run(NonZeroU16::new(hz).unwrap())
    }
    fn divider(hz: u16) -> Divider {
        Divider::for_hz(FAN_TIMER_HZ, NonZeroU16::new(hz).unwrap()).unwrap()
    }
    fn drive() -> FanDrive<Mock, WholeHz<FAN_TIMER_HZ>> {
        FanDrive::new(Mock::default(), WholeHz)
    }
    #[test]
    fn a_new_drive_stops_the_timer_once() {
        let mut d = drive();
        assert_eq!(d.hw.log, [Call::Stop]);
        d.hw.log.clear();
        assert_eq!(d.apply(Drive::Stop), Drive::Stop);
        assert_eq!(d.hw.log, []);
    }
    #[test]
    fn a_new_speed_stops_and_restarts_the_timer_and_the_same_one_does_not() {
        let mut d = drive();
        for hz in [100, 200] {
            d.hw.log.clear();
            assert_eq!(d.apply(run(hz)), run(hz));
            assert_eq!(d.hw.log, [Call::Stop, Call::Start(divider(hz))]);
            d.hw.log.clear();
            assert_eq!(d.apply(run(hz)), run(hz));
            assert_eq!(d.hw.log, []);
        }
        assert_eq!(d.apply(Drive::Stop), Drive::Stop);
        assert_eq!(d.hw.log, [Call::Stop]);
    }
    #[test]
    fn a_whole_hz_drive_keeps_the_counter_running_within_one_clock_step() {
        let mut d = FanDrive::new(
            Mock::default(),
            RpmTimer::WholeHz32 {
                timer_hz: FAN_TIMER_HZ,
            },
        );
        let rpm = |v| Drive::Run(Rpm::new(v).unwrap());
        assert_eq!(d.apply(rpm(390)), rpm(390));
        assert_eq!(d.hw.log.last(), Some(&Call::Start(divider(97))));
        d.hw.log.clear();
        assert_eq!(d.apply(rpm(391)), rpm(391));
        assert_eq!(d.hw.log, []);
        assert_eq!(d.apply(rpm(392)), rpm(392));
        assert_eq!(d.hw.log, [Call::Stop, Call::Start(divider(98))]);
    }

    #[test]
    fn a_speed_the_timer_cannot_make_stops() {
        let mut d = FanDrive::new(Mock::default(), WholeHz::<1>);
        d.hw.log.clear();
        assert_eq!(d.apply(run(100)), Drive::Stop);
        assert_eq!(d.hw.log, [Call::Stop]);
    }
    #[test]
    fn every_frequency_has_the_nearest_divider_with_half_duty() {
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
