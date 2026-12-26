//! Fan clock on TIM5. PC2, which the original firmware also switches with the
//! motor, stays an input: its role and polarity are not known.
pub use purifier_core::fan::{Divider, FanDrive, FanHw, WholeHz};

/// TIM5 kernel clock (APB1 timers). CortexSim derives it from RCC.
pub const FAN_TIMER_HZ: u32 = crate::clocks::APB1_TIMER_HZ;

#[cfg(feature = "hal")]
pub(super) fn stop_timer() {
    let tim = embassy_stm32::pac::TIM5;
    tim.ccer().modify(|w| w.set_cce(1, false));
    tim.cr1().modify(|w| w.set_cen(false));
}

/// Stop TIM5 channel 2.
///
/// The caller must mask interrupts (or be in HardFault) and must never return
/// to code that could call `apply` again.
#[cfg(feature = "hal")]
pub fn emergency_stop() {
    stop_timer();
}

#[cfg(feature = "hal")]
struct Tim5Hw {
    pwm: embassy_stm32::timer::simple_pwm::SimplePwm<'static, embassy_stm32::peripherals::TIM5>,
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
}

/// TIM5 channel 2 fan clock.
#[cfg(feature = "hal")]
pub struct FanClock {
    drive: FanDrive<Tim5Hw, WholeHz<FAN_TIMER_HZ>>,
}
#[cfg(feature = "hal")]
impl FanClock {
    /// Configure PA1 AF2 and take exclusive ownership of TIM5.
    pub fn new(
        tim: embassy_stm32::Peri<'static, embassy_stm32::peripherals::TIM5>,
        pin: embassy_stm32::Peri<'static, embassy_stm32::peripherals::PA1>,
    ) -> Self {
        use embassy_stm32::{
            gpio::OutputType,
            time::Hertz,
            timer::{
                low_level::CountingMode,
                simple_pwm::{PwmPin, SimplePwm},
            },
        };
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
        // supervisor deadline timer is counting. The routing is not measured on the board.
        embassy_stm32::pac::TIM5.smcr().write(|w| {
            use embassy_stm32::pac::timer::vals::{Sms, Ts};
            w.set_ts(Ts::ITR2);
            w.set_sms(Sms::GATED_MODE);
        });
        Self {
            drive: FanDrive::new(Tim5Hw { pwm }, WholeHz::<FAN_TIMER_HZ>),
        }
    }
    /// Apply the supervisor drive, without restarting an unchanged waveform.
    pub fn apply(&mut self, drive: purifier_core::Drive) -> purifier_core::Drive {
        // Serialize the final contact check and timer writes with EXTI4.
        critical_section::with(|_| {
            self.drive.apply(if super::contacts::inhibited() {
                purifier_core::Drive::Stop
            } else {
                drive
            })
        })
    }
}
