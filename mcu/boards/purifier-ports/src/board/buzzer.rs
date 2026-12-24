//! 4 Pro buzzer: TIM8 channel 4 on PC9. The timer's own interrupt counts the
//! periods of a note, so drawing the display does not stretch it.
use core::cell::Cell;
use cortex_m::{interrupt::Mutex, peripheral::NVIC};
use embassy_stm32::{
    interrupt,
    pac::{RCC, TIM8, timer::vals::Ocm},
};
use purifier_profiles::tone::{Note, Tone};

const CHANNEL: usize = 3;
/// A pause runs at this frequency, silently.
const PAUSE_HZ: u16 = 1000;

/// Notes still to come, and periods left of the current one.
static PLAY: Mutex<Cell<(&'static [Note], u32)>> = Mutex::new(Cell::new((&[], 0)));

/// Set the timer up. The pin already carries it.
pub(super) fn init() {
    RCC.apb2enr().modify(|w| w.set_tim8en(true));
    TIM8.psc().write_value(71); // 1 MHz
    TIM8.ccmr_output(1)
        .modify(|w| w.set_ocm(CHANNEL % 2, Ocm::PWM_MODE1));
    TIM8.ccer().modify(|w| w.set_cce(CHANNEL, true));
    TIM8.bdtr().modify(|w| w.set_moe(true));
    // SAFETY: the handler below uses the timer and `PLAY` only.
    unsafe { NVIC::unmask(interrupt::TIM8_UP) };
}

/// Start a tone. It replaces the one that sounds.
pub(super) fn play(tone: Tone) {
    cortex_m::interrupt::free(|cs| {
        PLAY.borrow(cs).set((tone.notes(), 0));
        next(PLAY.borrow(cs));
        TIM8.egr().write(|w| w.set_ug(true));
        TIM8.sr().modify(|w| w.set_uif(false));
        TIM8.dier().modify(|w| w.set_uie(true));
        TIM8.cr1().modify(|w| w.set_cen(true));
    });
}

/// Load the next note, or stop after the last.
fn next(play: &Cell<(&'static [Note], u32)>) {
    let Some((&(hz, ms), rest)) = play.get().0.split_first() else {
        silence();
        return;
    };
    let pitch = if hz == 0 { PAUSE_HZ } else { hz };
    let period = 1_000_000 / u32::from(pitch);
    TIM8.arr().write(|w| w.set_arr((period - 1) as u16));
    let high = if hz == 0 { 0 } else { period / 2 };
    TIM8.ccr(CHANNEL).write(|w| w.set_ccr(high as u16));
    play.set((rest, u32::from(ms) * u32::from(pitch) / 1000));
}

/// Silent at once, also from a fault. Before `init` there is nothing to stop.
pub(super) fn silence() {
    if RCC.apb2enr().read().tim8en() {
        TIM8.ccr(CHANNEL).write(|w| w.set_ccr(0));
        TIM8.dier().modify(|w| w.set_uie(false));
        TIM8.cr1().modify(|w| w.set_cen(false));
        TIM8.egr().write(|w| w.set_ug(true));
    }
}

#[interrupt]
fn TIM8_UP() {
    TIM8.sr().modify(|w| w.set_uif(false));
    cortex_m::interrupt::free(|cs| {
        let play = PLAY.borrow(cs);
        match play.get() {
            (rest, left) if left > 1 => play.set((rest, left - 1)),
            _ => next(play),
        }
    });
}
