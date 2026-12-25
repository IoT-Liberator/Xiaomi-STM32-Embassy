//! Which board this is. The 4, 4 Pro and Smartmi share one program, the Elite and the 4
//! with an STM32 another, so the choice is made at the start, before RAM is initialised and before any pin is driven.
//!
//! The memory for the settings and the climate sensor answer on other pins on each
//! board. PB6/PB7 and PB10/PB11 are a bus or keys to ground, so asking there is safe.
//! The transfer file names its board as well: where it disagrees, nothing is started.
use super::start::{keep_kind, kept_kind};
use embassy_stm32::pac::{self, i2c::I2c};
use slot_image::product::{TAG_LEN, TAG_ONE, Target, tag_at};

/// The board, found by [`find`] and kept in a backup register over the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    /// Xiaomi 4 with a GD32.
    Mb5 = 1,
    /// Xiaomi 4 Pro.
    Vb4 = 2,
    /// Smartmi.
    Za1 = 3,
    /// Xiaomi Elite.
    Meb1 = 4,
    /// Xiaomi 4 with an STM32.
    Mb5a = 5,
    /// Xiaomi 3H.
    Mb3 = 6,
}
use Kind::{Mb3, Mb5, Mb5a, Meb1, Vb4, Za1};

/// The boards of this program.
#[cfg(not(feature = "f412"))]
const BOARDS: [(Target, Kind); 3] = [(Target::Mb5, Mb5), (Target::Vb4, Vb4), (Target::Za1, Za1)];
#[cfg(feature = "f412")]
const BOARDS: [(Target, Kind); 3] = [
    (Target::Meb1, Meb1),
    (Target::Mb5a, Mb5a),
    (Target::Mb3, Mb3),
];

/// The board of this run. Only after the start has found it.
#[must_use]
pub fn kind() -> Kind {
    match kept_kind() {
        1 => Mb5,
        2 => Vb4,
        3 => Za1,
        4 => Meb1,
        5 => Mb5a,
        6 => Mb3,
        // The note is gone. Nothing may run as another board: the next start asks again.
        _ => {
            cortex_m::interrupt::disable();
            cortex_m::peripheral::SCB::sys_reset()
        }
    }
}

pub(super) fn remember(kind: Kind) {
    keep_kind(kind as u16);
}

/// The board that the transfer file names.
pub(super) fn named() -> Option<Kind> {
    let at = if cfg!(feature = "uni") {
        TAG_ONE
    } else {
        tag_at(cfg!(feature = "f412"))
    } as *const u8;
    // SAFETY: flash inside the application's region on every board.
    let tag: [u8; TAG_LEN] =
        core::array::from_fn(|n| unsafe { core::ptr::read_volatile(at.add(n)) });
    BOARDS
        .into_iter()
        .find_map(|(t, kind)| t.is_named(&tag).then_some(kind))
}

/// What is to be done with the answers of the board and of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Found {
    Board(Kind),
    /// The file is for another board. Its loader took it, so that is the way back.
    WrongFile(Kind),
    Unknown,
}

pub(super) const fn judge(board: Option<Kind>, file: Option<Kind>) -> Found {
    match (board, file) {
        (Some(b), Some(f)) if b as u8 != f as u8 => Found::WrongFile(f),
        (Some(k), _) | (None, Some(k)) => Found::Board(k),
        (None, None) => Found::Unknown,
    }
}

const MEMORY: u8 = 0x50;
const CLIMATE: u8 = 0x44;
/// No board has a device here. An answer means that nothing pulls the line up.
const NOBODY: u8 = 0x2A;
/// A device that writes or measures is silent for some milliseconds.
const ROUNDS: usize = 20;
/// Reads of a flag, a few milliseconds of the internal clock.
const POLLS: usize = 2000;

/// `None`: the bus is blocked or no bus at all.
fn answers(regs: I2c, address: u8) -> Option<bool> {
    let wait = |done: &dyn Fn() -> bool| (0..POLLS).any(|_| done());
    regs.sr1().modify(|w| w.set_af(false));
    if !wait(&|| !regs.sr2().read().busy()) {
        return None;
    }
    regs.cr1().modify(|w| w.set_start(true));
    if !wait(&|| regs.sr1().read().start()) {
        return None;
    }
    regs.dr().write(|w| w.set_dr(address << 1));
    let over = wait(&|| {
        let s = regs.sr1().read();
        s.addr() || s.af()
    });
    let there = regs.sr1().read().addr();
    let _ = regs.sr2().read();
    regs.cr1().modify(|w| w.set_stop(true));
    let free = wait(&|| !regs.cr1().read().stop());
    (over && free).then_some(there)
}

pub(super) fn find() -> Found {
    judge(probe::ask(), named())
}

#[cfg(not(feature = "f412"))]
mod probe {
    use super::*;
    use embassy_stm32::pac::{AFIO, GPIOB, RCC, gpio::regs::Cr};

    #[derive(Clone, Copy, Default)]
    struct Bus {
        dead: bool,
        memory: bool,
        climate: bool,
    }

    impl Bus {
        fn ask(&mut self, regs: I2c) {
            if self.dead {
                return;
            }
            let mut one = |address| match answers(regs, address) {
                Some(there) => there,
                None => {
                    self.dead = true;
                    false
                }
            };
            if one(NOBODY) {
                self.dead = true;
                return;
            }
            let (memory, climate) = (one(MEMORY), one(CLIMATE));
            self.memory |= memory;
            self.climate |= climate;
        }
    }

    const fn board(first: (bool, bool), second: (bool, bool)) -> Option<Kind> {
        match (first, second) {
            ((false, false), (true, _)) => Some(Vb4),
            ((true, true), (false, false)) => Some(Mb5),
            ((true, false), (false, true)) => Some(Za1),
            _ => None,
        }
    }

    /// Ask on both pairs of pins. The core runs on its internal 8 MHz. Leaves the pins as
    /// inputs and the controllers in reset.
    pub(super) fn ask() -> Option<Kind> {
        RCC.apb2enr().modify(|w| {
            w.set_afioen(true);
            w.set_gpioben(true);
        });
        // Both controllers on their usual pins, SWD without JTAG.
        AFIO.mapr().write(|w| w.0 = 2 << 24);
        let (low, high) = (GPIOB.cr(0).read().0, GPIOB.cr(1).read().0);
        // PB6, PB7 and PB10, PB11: slow open drain, driven by the controllers.
        GPIOB.cr(0).write_value(Cr(low & 0x00FF_FFFF | 0xEE00_0000));
        GPIOB
            .cr(1)
            .write_value(Cr(high & 0xFFFF_00FF | 0x0000_EE00));
        RCC.apb1enr().modify(|w| {
            w.set_i2c1en(true);
            w.set_i2c2en(true);
        });
        reset(true);
        reset(false);
        let mut buses = [(pac::I2C1, Bus::default()), (pac::I2C2, Bus::default())];
        for (regs, _) in &buses {
            regs.cr2().write(|w| w.set_freq(8));
            regs.ccr().write(|w| w.set_ccr(40));
            regs.trise().write(|w| w.set_trise(9));
            regs.cr1().write(|w| w.set_pe(true));
        }
        let mut found = None;
        for _ in 0..ROUNDS {
            for (regs, bus) in &mut buses {
                bus.ask(*regs);
            }
            let [a, b] = buses.map(|(_, b)| (b.memory, b.climate));
            found = board(a, b);
            if found.is_some() || buses.iter().all(|(_, b)| b.dead) {
                break;
            }
            cortex_m::asm::delay(8000);
        }
        for (regs, _) in &buses {
            regs.cr1().write(|_| {});
        }
        reset(true);
        reset(false);
        RCC.apb1enr().modify(|w| {
            w.set_i2c1en(false);
            w.set_i2c2en(false);
        });
        GPIOB.cr(0).write_value(Cr(low & 0x00FF_FFFF | 0x4400_0000));
        GPIOB
            .cr(1)
            .write_value(Cr(high & 0xFFFF_00FF | 0x0000_4400));
        found
    }

    fn reset(on: bool) {
        RCC.apb1rstr().modify(|w| {
            w.set_i2c1rst(on);
            w.set_i2c2rst(on);
        });
    }
}

#[cfg(feature = "f412")]
mod probe {
    use super::*;
    use embassy_stm32::pac::{
        GPIOA, GPIOB, GPIOC, RCC,
        gpio::{
            Gpio,
            vals::{Moder, Ot, Pupdr},
        },
    };

    /// Touch controllers: the Elite's keys and the 3H's.
    const KEYS: u8 = 0x15;
    const KEY: u8 = 0x10;
    /// Where the original firmware leaves the name of the family.
    const MARKER: u16 = 0x20;

    fn open(port: Gpio, pin: usize) {
        port.otyper().modify(|w| w.set_ot(pin, Ot::OPEN_DRAIN));
        port.pupdr().modify(|w| w.set_pupdr(pin, Pupdr::PULL_UP));
        port.afr(pin / 8).modify(|w| w.set_afr(pin % 8, 4));
        port.moder().modify(|w| w.set_moder(pin, Moder::ALTERNATE));
    }

    /// An input as after a reset.
    fn close(port: Gpio, pin: usize) {
        port.moder().modify(|w| w.set_moder(pin, Moder::INPUT));
        port.pupdr().modify(|w| w.set_pupdr(pin, Pupdr::FLOATING));
        port.otyper().modify(|w| w.set_ot(pin, Ot::PUSH_PULL));
        port.afr(pin / 8).modify(|w| w.set_afr(pin % 8, 0));
    }

    /// 100 kHz from the internal 16 MHz.
    fn begin(regs: I2c) {
        regs.cr1().write(|_| {});
        regs.cr2().write(|w| w.set_freq(16));
        regs.ccr().write(|w| w.set_ccr(80));
        regs.trise().write(|w| w.set_trise(17));
        regs.cr1().write(|w| w.set_pe(true));
    }

    /// Ask until one of the answers decides. PA8 and PC9 are a bus on the Elite, on the 4
    /// a key to ground and a pin that nothing is known of. PB6 and PB7 are a bus on the 4,
    /// but the line to the Wi-Fi module on the Elite: only when no Elite answers and the
    /// file does not name one are they touched.
    pub(super) fn ask() -> Option<Kind> {
        RCC.ahb1enr().modify(|w| {
            w.set_gpioaen(true);
            w.set_gpioben(true);
            w.set_gpiocen(true);
        });
        RCC.apb1enr().modify(|w| {
            w.set_i2c1en(true);
            w.set_i2c3en(true);
        });
        reset();
        open(GPIOA, 8);
        open(GPIOC, 9);
        begin(pac::I2C3);
        let mut found = rounds(pac::I2C3, |regs| {
            if answers(regs, KEYS)? || answers(regs, CLIMATE)? {
                Some(Some(Meb1))
            } else {
                Some(answers(regs, KEY)?.then_some(Mb3))
            }
        });
        pac::I2C3.cr1().write(|_| {});
        close(GPIOA, 8);
        close(GPIOC, 9);
        if found.is_none() && named() != Some(Meb1) {
            open(GPIOB, 6);
            open(GPIOB, 7);
            begin(pac::I2C1);
            found = rounds(pac::I2C1, |regs| {
                Some(if answers(regs, MEMORY)? {
                    family(regs)
                } else {
                    None
                })
            });
            pac::I2C1.cr1().write(|_| {});
            close(GPIOB, 6);
            close(GPIOB, 7);
        }
        reset();
        RCC.apb1enr().modify(|w| {
            w.set_i2c1en(false);
            w.set_i2c3en(false);
        });
        found
    }

    fn reset() {
        for on in [true, false] {
            RCC.apb1rstr().modify(|w| {
                w.set_i2c1rst(on);
                w.set_i2c3rst(on);
            });
        }
    }

    fn rounds(regs: I2c, mut ask: impl FnMut(I2c) -> Option<Option<Kind>>) -> Option<Kind> {
        for _ in 0..ROUNDS {
            if answers(regs, NOBODY)? {
                return None;
            }
            let found = ask(regs)?;
            if found.is_some() {
                return found;
            }
            cortex_m::asm::delay(16_000);
        }
        None
    }

    /// The name in the memory: `smartmi_air_va2` on the 4 and 4 Pro, `smartmi_air_ma4` on
    /// the 3H.
    fn family(regs: I2c) -> Option<Kind> {
        let wait = |done: &dyn Fn() -> bool| (0..POLLS).any(|_| done());
        let start = |address: u8| {
            regs.cr1().modify(|w| w.set_start(true));
            let up = wait(&|| regs.sr1().read().start());
            regs.dr().write(|w| w.set_dr(address));
            up && wait(&|| regs.sr1().read().addr())
        };
        let send = |byte: u8| {
            regs.dr().write(|w| w.set_dr(byte));
            wait(&|| regs.sr1().read().btf())
        };
        let mut right = start(MEMORY << 1);
        let _ = regs.sr2().read();
        let [high, low] = (MARKER + 12).to_be_bytes();
        right = right && send(high) && send(low);
        regs.cr1().modify(|w| w.set_ack(true));
        right = right && start(MEMORY << 1 | 1);
        let _ = regs.sr2().read();
        let mut end = [0; 4];
        for (n, letter) in end.iter_mut().enumerate() {
            // The byte after this one is not wanted any more.
            if n == 2 {
                right = right && wait(&|| regs.sr1().read().btf());
                regs.cr1().modify(|w| w.set_ack(false));
            } else {
                right = right && wait(&|| regs.sr1().read().rxne());
            }
            if n == 3 {
                regs.cr1().modify(|w| w.set_stop(true));
            }
            *letter = regs.dr().read().dr();
        }
        regs.cr1().modify(|w| w.set_stop(true));
        let free = wait(&|| !regs.cr1().read().stop());
        match &end {
            b"va2\0" if right && free => Some(Mb5a),
            b"ma4\0" if right && free => Some(Mb3),
            _ => None,
        }
    }
}
