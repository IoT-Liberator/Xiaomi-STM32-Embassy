//! The buzzer: a timer channel at half duty. The timer's own interrupt counts
//! the periods of a note, so drawing the display does not stretch it.
//!
//! The Elite has a chime. Its tone line runs on, and a pulse on a second line
//! strikes it, 6 ms long as in the original. The note begins as the pulse ends.
use core::cell::Cell;
use cortex_m::{interrupt::Mutex, peripheral::NVIC};
use embassy_stm32::{interrupt, pac};
use purifier_profiles::tone::Note;

use embassy_stm32::pac::timer::TimGp16;

/// The Elite has a chime: TIM14 and a line that strikes it. The others have TIM8.
fn chime() -> bool {
    super::identify::kind() == super::Kind::Meb1
}

/// Both have the registers of a general-purpose timer at the same places.
fn timer() -> TimGp16 {
    #[cfg(feature = "f412")]
    if chime() {
        // SAFETY: see above.
        return unsafe { TimGp16::from_ptr(pac::TIM14.as_ptr()) };
    }
    // SAFETY: see above.
    unsafe { TimGp16::from_ptr(pac::TIM8.as_ptr()) }
}

fn channel() -> usize {
    match super::identify::kind() {
        super::Kind::Meb1 => 0,
        super::Kind::Vb4 => 3,
        _ => 2,
    }
}

/// TIM14 is on the slower bus, TIM8 on the faster.
fn clock() -> u32 {
    let clocks = super::clocks::clocks();
    if chime() { clocks.timer } else { clocks.sys }
}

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
    #[cfg(feature = "f412")]
    if chime() {
        return pac::RCC.apb1enr().read().tim14en();
    }
    pac::RCC.apb2enr().read().tim8en()
}

/// Set the timer up. The pin already carries it.
pub(super) fn init() {
    #[cfg(feature = "f412")]
    if chime() {
        pac::RCC.apb1enr().modify(|w| w.set_tim14en(true));
    }
    if !chime() {
        pac::RCC.apb2enr().modify(|w| w.set_tim8en(true));
    }
    timer().psc().write_value((clock() / 1_000_000 - 1) as u16);
    timer()
        .ccmr_output(channel() / 2)
        .modify(|w| w.set_ocm(channel() % 2, pac::timer::vals::Ocm::PWM_MODE1));
    timer().ccer().modify(|w| w.set_cce(channel(), true));
    if !chime() {
        pac::TIM8.bdtr().modify(|w| w.set_moe(true));
    }
    // SAFETY: the handler below uses the timer, the chime's line and `PLAY` only.
    unsafe {
        #[cfg(feature = "f412")]
        NVIC::unmask(if chime() {
            interrupt::TIM8_TRG_COM_TIM14
        } else {
            interrupt::TIM8_UP_TIM13
        });
        #[cfg(not(feature = "f412"))]
        NVIC::unmask(interrupt::TIM8_UP);
    }
}

/// The chime's line. The other boards have none.
fn strike(on: bool) {
    if chime() {
        pac::GPIOA
            .bsrr()
            .write_value(pac::gpio::regs::Bsrr(1 << if on { 1 } else { 17 }));
    }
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
        timer().egr().write(|w| w.set_ug(true));
        timer().sr().modify(|w| w.set_uif(false));
        timer().dier().modify(|w| w.set_uie(true));
        timer().cr1().modify(|w| w.set_cen(true));
    });
}

/// Strike for the next note, load it, or stop after the last.
fn next(play: &Cell<Play>) {
    let now = play.get();
    let Some((&(hz, ms), rest)) = now.rest.split_first() else {
        silence();
        return;
    };
    if chime() && !now.striking {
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
    let pulse = if chime() && !rest.is_empty() {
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
    timer().arr().write(|w| w.set_arr((period - 1) as u16));
    let high = if sounds { period / 2 } else { 0 };
    timer().ccr(channel()).write(|w| w.set_ccr(high as u16));
}

/// Silent at once, also from a fault. Before `init` there is nothing to stop.
pub(super) fn silence() {
    if enabled() {
        timer().ccr(channel()).write(|w| w.set_ccr(0));
        timer().dier().modify(|w| w.set_uie(false));
        timer().cr1().modify(|w| w.set_cen(false));
        timer().egr().write(|w| w.set_ug(true));
        strike(false);
    }
}

fn period_over() {
    timer().sr().modify(|w| w.set_uif(false));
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

#[cfg(feature = "f412")]
super::interrupts::handlers! { TIM8_TRG_COM_TIM14 => period_over(); }

#[cfg(feature = "f412")]
super::interrupts::handlers! { TIM8_UP_TIM13 => period_over(); }

#[cfg(not(feature = "f412"))]
super::interrupts::handlers! { TIM8_UP => period_over(); }
