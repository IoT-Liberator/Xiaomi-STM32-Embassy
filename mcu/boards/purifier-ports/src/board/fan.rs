//! The fan command line. What charges the air goes off with every emergency stop.
use embassy_stm32::{pac, timer::simple_pwm::SimplePwm};
use purifier_core::fan::{Divider, FanDrive, FanHw, RpmTimer};

use embassy_stm32::{pac::timer::TimGp16, peripherals};
use purifier_profiles::motor::MotorProfile;

/// Timer, channel from zero and profile of the board.
fn motor() -> (TimGp16, usize, MotorProfile) {
    use purifier_profiles::motor::{MB5, MEB1, VB4, ZA1};
    match super::identify::kind() {
        super::Kind::Meb1 => (pac::TIM3, 1, MEB1),
        super::Kind::Mb5 | super::Kind::Mb5a => (second(), 1, MB5),
        super::Kind::Vb4 => (pac::TIM4, 2, VB4),
        super::Kind::Za1 => (second(), 1, ZA1),
    }
}

/// TIM2 counts to 32 bits on the STM32. Its registers have the same places, and no
/// speed needs more than 16 bits.
fn second() -> TimGp16 {
    // SAFETY: the registers of a general-purpose timer.
    unsafe { TimGp16::from_ptr(pac::TIM2.as_ptr()) }
}

/// The set-up timer, kept for the run.
pub(super) enum Pwm {
    #[cfg(feature = "f412")]
    Three(#[allow(dead_code)] SimplePwm<'static, peripherals::TIM3>),
    Two(#[allow(dead_code)] SimplePwm<'static, peripherals::TIM2>),
    #[cfg(not(feature = "f412"))]
    Four(#[allow(dead_code)] SimplePwm<'static, peripherals::TIM4>),
}

pub(super) struct Fan {
    _pwm: Pwm,
    /// Looked up once: the clock stands still while a new speed is written.
    timer: TimGp16,
    channel: usize,
}
pub(super) type Motor = FanDrive<Fan, RpmTimer>;

pub(super) fn new(pwm: Pwm) -> Motor {
    let (timer, channel, motor) = motor();
    timer
        .ccer()
        .modify(|w| w.set_ccp(channel, motor.active_low));
    FanDrive::new(
        Fan {
            _pwm: pwm,
            timer,
            channel,
        },
        motor.codec,
    )
}

impl FanHw for Fan {
    fn clock_stop(&mut self) {
        stop(self.timer, self.channel);
    }

    fn clock_start(&mut self, d: Divider) {
        let Self { timer, channel, .. } = *self;
        // Every selected codec is 16-bit. Write while the channel and
        // counter are disabled, then latch the complete pair together.
        timer.psc().write_value(d.psc);
        timer.arr().write(|w| w.set_arr(d.arr as u16));
        timer.ccr(channel).write(|w| w.set_ccr(d.ccr as u16));
        timer.egr().write(|w| w.set_ug(true));
        timer.ccer().modify(|w| w.set_cce(channel, true));
        timer.cr1().modify(|w| w.set_cen(true));
    }
}

/// Stop the fan command without waiting for locks, timers or interrupts.
/// A panic path must halt after this call. It does not update task state.
pub fn emergency_stop() {
    stop_clock();
    super::charge::off();
}

fn stop_clock() {
    let (timer, channel, _) = motor();
    stop(timer, channel);
}

fn stop(timer: TimGp16, channel: usize) {
    timer.ccer().modify(|w| w.set_cce(channel, false));
    timer.cr1().modify(|w| w.set_cen(false));
}
