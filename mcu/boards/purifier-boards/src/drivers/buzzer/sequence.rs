//! The timer interrupt counts the periods of a note so display transfers
//! cannot extend its duration.
//!
//! The Elite has a chime. Its tone line runs on, and a pulse on a second line
//! strikes it, 6 ms long as in the original. The note begins as the pulse ends.
use core::cell::Cell;
use cortex_m::peripheral::NVIC;
use critical_section::Mutex;
use embassy_stm32::{interrupt, pac};
use purifier_profiles::tone::Note;

use super::{COUNTER_HZ, TIMER, configure, load, output};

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
    #[cfg(feature = "wiring-meb1")]
    {
        pac::RCC.apb1enr().read().tim14en()
    }
    #[cfg(not(feature = "wiring-meb1"))]
    {
        pac::RCC.apb2enr().read().tim8en()
    }
}

/// Set the timer up. The pin already carries it.
#[allow(unsafe_code)]
pub(crate) fn init() {
    configure();
    // SAFETY: the handler below uses the timer, the chime's line and `PLAY` only.
    unsafe {
        #[cfg(feature = "wiring-meb1")]
        NVIC::unmask(interrupt::TIM8_TRG_COM_TIM14);
        #[cfg(all(not(stm32f4), not(feature = "wiring-meb1")))]
        NVIC::unmask(interrupt::TIM8_UP);
        #[cfg(stm32f4)]
        NVIC::unmask(interrupt::TIM8_UP_TIM13);
    }
}

/// The chime's line. The other boards have none.
fn strike(on: bool) {
    #[cfg(feature = "wiring-meb1")]
    crate::board::wiring::CHIME_STRIKE.set(on);
    #[cfg(not(feature = "wiring-meb1"))]
    let _ = on;
}

const fn periods(pitch: u16, ms: u16) -> u32 {
    pitch as u32 * ms as u32 / 1000
}

/// Start a tone. It replaces the one that sounds.
pub(crate) fn play(notes: &'static [Note]) {
    if notes.is_empty() {
        return;
    }
    critical_section::with(|cs| {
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
    if cfg!(feature = "wiring-meb1") && !now.striking {
        // The tone of the note before runs on under the pulse. Ahead of the
        // first there is none.
        if now.left == 0 && now.pitch == PAUSE_HZ {
            load(COUNTER_HZ / u32::from(PAUSE_HZ), false);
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
    load(COUNTER_HZ / u32::from(pitch), hz != 0);
    strike(false);
    let pulse = if cfg!(feature = "wiring-meb1") && !rest.is_empty() {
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

/// Silent at once, also from a fault. Before `init` there is nothing to stop.
pub(crate) fn silence() {
    if enabled() {
        output(0, false);
        TIMER.dier().modify(|w| w.set_uie(false));
        TIMER.cr1().modify(|w| w.set_cen(false));
        TIMER.egr().write(|w| w.set_ug(true));
        strike(false);
    }
}

fn period_over() {
    TIMER.sr().modify(|w| w.set_uif(false));
    critical_section::with(|cs| {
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

#[cfg(feature = "wiring-meb1")]
#[interrupt]
fn TIM8_TRG_COM_TIM14() {
    period_over();
}

#[cfg(all(not(stm32f4), not(feature = "wiring-meb1")))]
#[interrupt]
fn TIM8_UP() {
    period_over();
}

#[cfg(stm32f4)]
#[interrupt]
fn TIM8_UP_TIM13() {
    // TIM13 supplies indicator PWM without interrupts.
    if TIMER.dier().read().uie() && TIMER.sr().read().uif() {
        period_over();
    }
}
