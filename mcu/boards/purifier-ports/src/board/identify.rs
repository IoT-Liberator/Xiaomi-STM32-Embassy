//! Which board this is. The 4, 4 Pro and Smartmi share one program, so the choice is
//! made at the start, before RAM is initialised and before any pin is driven.
//!
//! The memory for the settings and the climate sensor answer on other pins on each
//! board. PB6/PB7 and PB10/PB11 are a bus or keys to ground, so asking there is safe.
//! The transfer file names its board as well: where it disagrees, nothing is started.
use super::start::{keep_kind, kept_kind};
use embassy_stm32::pac::{self, AFIO, GPIOB, RCC, gpio::regs::Cr};
use slot_image::product::{TAG, Target};

/// The board, found by [`find`] and kept in a backup register over the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    /// Xiaomi 4.
    Mb5 = 1,
    /// Xiaomi 4 Pro.
    Vb4 = 2,
    /// Smartmi.
    Za1 = 3,
}
use Kind::{Mb5, Vb4, Za1};

/// The board of this run. Only after the start has found it.
#[must_use]
pub fn kind() -> Kind {
    match kept_kind() {
        1 => Mb5,
        2 => Vb4,
        _ => Za1,
    }
}

pub(super) fn remember(kind: Kind) {
    keep_kind(kind as u16);
}

/// The board that the transfer file names.
pub(super) fn named() -> Option<Kind> {
    // SAFETY: flash inside the application's region on every board.
    let tag: [u8; 16] =
        core::array::from_fn(|n| unsafe { core::ptr::read_volatile((TAG as *const u8).add(n)) });
    [(Target::Mb5, Mb5), (Target::Vb4, Vb4), (Target::Za1, Za1)]
        .into_iter()
        .find_map(|(t, kind)| (Some(tag) == t.tag()).then_some(kind))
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

#[derive(Clone, Copy, Default)]
struct Bus {
    dead: bool,
    memory: bool,
    climate: bool,
}

/// `None`: the bus is blocked or no bus at all.
fn answers(regs: pac::i2c::I2c, address: u8) -> Option<bool> {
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

impl Bus {
    fn ask(&mut self, regs: pac::i2c::I2c) {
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
fn ask() -> Option<Kind> {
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

pub(super) fn find() -> Found {
    judge(ask(), named())
}
