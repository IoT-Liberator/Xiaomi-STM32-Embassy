//! The buzzer: a timer channel at half duty. The timer's own interrupt counts
//! the periods of a note, so drawing the display does not stretch it.
//!
//! The Elite has a chime. Its tone line runs on, and a pulse on a second line
//! strikes it, 6 ms long as in the original. The note begins as the pulse ends.
use core::cell::Cell;
use cortex_m::{interrupt::Mutex, peripheral::NVIC};
use embassy_stm32::{interrupt, pac};
use purifier_profiles::tone::Note;

#[cfg(feature = "meb1")]
mod timer {
    pub(super) use embassy_stm32::pac::TIM14 as TIMER;
    pub(super) fn channel() -> usize {
        0
    }
    pub(super) fn clock() -> u32 {
        super::super::clocks::clocks().timer
    }
}
#[cfg(not(feature = "meb1"))]
mod timer {
    pub(super) use embassy_stm32::pac::TIM8 as TIMER;
    pub(super) fn channel() -> usize {
        if super::super::identify::kind() == super::super::Kind::Vb4 {
            3
        } else {
            2
        }
    }
    pub(super) fn clock() -> u32 {
        super::super::clocks::clocks().sys
    }
}
use timer::{TIMER, channel, clock};

/// A pause runs at this frequency, silently.
const PAUSE_HZ: u16 = 1000;
/// Length of the pulse that strikes the chime.
const STRIKE_MS: u16 = 6;

#[derive(Clone, Copy)]
struct Play {
    /// Notes still to come.
    rest: &'static [Note],
    /// Pitch of the current one and the periods left of it.
    pitch: u16,
    left: u32,
    /// The pulse for the next note is on.
    striking: bool,
}

static PLAY: Mutex<Cell<Play>> = Mutex::new(Cell::new(Play {
    rest: &[],
    pitch: PAUSE_HZ,
    left: 0,
    striking: false,
}));

fn enabled() -> bool {
    #[cfg(feature = "meb1")]
    {
        pac::RCC.apb1enr().read().tim14en()
    }
    #[cfg(not(feature = "meb1"))]
    {
        pac::RCC.apb2enr().read().tim8en()
    }
}

/// Set the timer up. The pin already carries it.
pub(super) fn init() {
    #[cfg(feature = "meb1")]
    pac::RCC.apb1enr().modify(|w| w.set_tim14en(true));
    #[cfg(not(feature = "meb1"))]
    pac::RCC.apb2enr().modify(|w| w.set_tim8en(true));
    TIMER.psc().write_value((clock() / 1_000_000 - 1) as u16);
    TIMER
        .ccmr_output(channel() / 2)
        .modify(|w| w.set_ocm(channel() % 2, pac::timer::vals::Ocm::PWM_MODE1));
    TIMER.ccer().modify(|w| w.set_cce(channel(), true));
    #[cfg(not(feature = "meb1"))]
    TIMER.bdtr().modify(|w| w.set_moe(true));
    // SAFETY: the handler below uses the timer, the chime's line and `PLAY` only.
    unsafe {
        #[cfg(feature = "meb1")]
        NVIC::unmask(interrupt::TIM8_TRG_COM_TIM14);
        #[cfg(not(feature = "meb1"))]
        NVIC::unmask(interrupt::TIM8_UP);
    }
}

/// The chime's line. The other boards have none.
fn strike(on: bool) {
    #[cfg(feature = "meb1")]
    pac::GPIOA
        .bsrr()
        .write_value(pac::gpio::regs::Bsrr(1 << if on { 1 } else { 17 }));
    #[cfg(not(feature = "meb1"))]
    let _ = on;
}

const fn periods(pitch: u16, ms: u16) -> u32 {
    pitch as u32 * ms as u32 / 1000
}

/// Start a tone. It replaces the one that sounds.
pub(super) fn play(notes: &'static [Note]) {
    if notes.is_empty() {
        return;
    }
    cortex_m::interrupt::free(|cs| {
        let play = PLAY.borrow(cs);
        strike(false);
        play.set(Play {
            rest: notes,
            pitch: PAUSE_HZ,
            left: 0,
            striking: false,
        });
        next(play);
        TIMER.egr().write(|w| w.set_ug(true));
        TIMER.sr().modify(|w| w.set_uif(false));
        TIMER.dier().modify(|w| w.set_uie(true));
        TIMER.cr1().modify(|w| w.set_cen(true));
    });
}

/// Strike for the next note, load it, or stop after the last.
fn next(play: &Cell<Play>) {
    let now = play.get();
    let Some((&(hz, ms), rest)) = now.rest.split_first() else {
        silence();
        return;
    };
    if cfg!(feature = "meb1") && !now.striking {
        // The tone of the note before runs on under the pulse. Ahead of the
        // first there is none.
        if now.left == 0 && now.pitch == PAUSE_HZ {
            load(PAUSE_HZ, false);
        }
        strike(true);
        play.set(Play {
            left: periods(now.pitch, STRIKE_MS),
            striking: true,
            ..now
        });
        return;
    }
    let pitch = if hz == 0 { PAUSE_HZ } else { hz };
    load(pitch, hz != 0);
    strike(false);
    let pulse = if cfg!(feature = "meb1") && !rest.is_empty() {
        STRIKE_MS
    } else {
        0
    };
    play.set(Play {
        rest,
        pitch,
        left: periods(pitch, ms - pulse),
        striking: false,
    });
}

fn load(pitch: u16, sounds: bool) {
    let period = 1_000_000 / u32::from(pitch);
    TIMER.arr().write(|w| w.set_arr((period - 1) as u16));
    let high = if sounds { period / 2 } else { 0 };
    TIMER.ccr(channel()).write(|w| w.set_ccr(high as u16));
}

/// Silent at once, also from a fault. Before `init` there is nothing to stop.
pub(super) fn silence() {
    if enabled() {
        TIMER.ccr(channel()).write(|w| w.set_ccr(0));
        TIMER.dier().modify(|w| w.set_uie(false));
        TIMER.cr1().modify(|w| w.set_cen(false));
        TIMER.egr().write(|w| w.set_ug(true));
        strike(false);
    }
}

fn period_over() {
    TIMER.sr().modify(|w| w.set_uif(false));
    cortex_m::interrupt::free(|cs| {
        let play = PLAY.borrow(cs);
        let now = play.get();
        if now.left > 1 {
            play.set(Play {
                left: now.left - 1,
                ..now
            });
        } else {
            next(play);
        }
    });
}

#[cfg(feature = "meb1")]
#[interrupt]
fn TIM8_TRG_COM_TIM14() {
    period_over();
}

#[cfg(not(feature = "meb1"))]
#[interrupt]
fn TIM8_UP() {
    period_over();
}
