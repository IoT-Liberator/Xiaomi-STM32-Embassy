//! Fan clock and optional brake sequencing. PC2 polarity remains unverified.
pub use purifier_core::fan::{BrakeParams, Divider, FanDrive, FanHw, Level, StopPolicy, WholeHz};

/// TIM5 kernel clock (APB1 timers). Keep in sync with the Renode platform.
pub const FAN_TIMER_HZ: u32 = crate::clocks::APB1_TIMER_HZ;

#[cfg(feature = "hal")]
const fn stop_policy() -> StopPolicy {
    if cfg!(feature = "fan-brake") {
        StopPolicy::ClockAndBrake(brake_params())
    } else {
        StopPolicy::ClockOnly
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
// motor clock runs [V]. Its electrical role and polarity require a bench measurement.
#[cfg(any(feature = "sim", test))]
const fn sim_brake_params() -> BrakeParams {
    BrakeParams {
        asserted: Level::Low,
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
    #[cfg(feature = "mutant-brake-not-asserted")]
    fn brake_assert(&mut self, _level: Level) {}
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
    drive: FanDrive<Tim5Hw, WholeHz<FAN_TIMER_HZ>>,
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
                stop_policy(),
                WholeHz::<FAN_TIMER_HZ>,
            ),
        }
    }
    /// Apply the supervisor drive, without restarting an unchanged waveform.
    pub fn apply(&mut self, drive: purifier_core::Drive) -> purifier_core::Drive {
        self.drive.apply(drive)
    }
}

#[test]
fn simulation_brake_placeholder_is_low() {
    assert_eq!(sim_brake_params().asserted, Level::Low);
}
