//! Which blocks does the loader actually touch? Attach counters to the
//! STM32F412 bus for one boot. A power cycle creates a fresh peripheral set.
mod bus;

use super::{host::Host, image::*, machine::*};
use bus::{attach, Access};
use std::{cell::Cell, collections::BTreeSet, rc::Rc};

/// Pair each flash store at the peripheral with its CPU watchpoint.
pub fn observe_flash(m: &Machine, request: Rc<Cell<Option<u8>>>) {
    attach(m, FLASH, Access::Flash(request));
}

/// The captured receiver accesses reserved USART1 words after a 1 KiB STX
/// packet. The reference bench supplies zero-initialized storage at those
/// offsets. This experiment makes no claim about the physical device.
#[derive(Default)]
pub struct ReservedUart {
    reads_20: Cell<u64>,
    word_2c: Word,
    word_34: Word,
}

#[derive(Default)]
struct Word {
    reads: Cell<u64>,
    writes: Cell<u64>,
    value: Cell<u32>,
}

impl ReservedUart {
    fn word(&self, offset: u32) -> Option<&Word> {
        match offset {
            0x2c => Some(&self.word_2c),
            0x34 => Some(&self.word_34),
            _ => None,
        }
    }

    pub fn assert_exercised(&self) {
        assert!(self.reads_20.get() > 0);
        for word in [&self.word_2c, &self.word_34] {
            assert!(word.reads.get() > 0);
            assert!(word.writes.get() > 0);
        }
    }
}

pub fn observe_reserved_uart(m: &mut Machine) -> Rc<ReservedUart> {
    let registers = Rc::new(ReservedUart::default());
    attach(m, USART1, Access::ReservedUart(Rc::clone(&registers)));
    registers
}

/// Inject an RCC clock-switch status that remains on PLL. CFGR writes
/// still reach the RCC and all bits except SWS retain their device values.
pub fn hold_pll_status(m: &Machine) {
    attach(m, RCC, Access::HoldPll);
}

/// Count actual input-data reads across all GPIO ports, independently
/// of the levels driven from the outside.
pub fn observe_gpio_inputs(m: &mut Machine) -> Rc<Cell<u64>> {
    let count = Rc::new(Cell::new(0));
    for port in m
        .mcu
        .chip
        .periphs
        .iter()
        .filter(|p| p.name.starts_with("GPIO"))
    {
        attach(m, port.base, Access::GpioInput(Rc::clone(&count)));
    }
    count
}

fn watchdog(boot: &[u8]) {
    for flag in [0, 1] {
        let mut m = Machine::new(boot, flag, &primary_slot(), &primary_slot(), Host::silent());
        let count = Rc::new(Cell::new(0));
        for base in [0x4000_2c00, 0x4000_3000] {
            attach(&m, base, Access::Any(Rc::clone(&count)));
        }
        let exit = m.run();
        assert_eq!(exit, if flag == 0 { Exit::Entry } else { Exit::Reset });
        assert_eq!(count.get(), 0, "window or independent watchdog accessed");
    }
}
both_loaders! {
    leaves_watchdogs_alone  =>  watchdog();
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn update_window_peripherals() {
    let mut m = Machine::new(stock(), 1, &primary_slot(), &primary_slot(), Host::silent());
    let mut counters = Vec::new();
    for peripheral in m.mcu.chip.periphs {
        let count = Rc::new(Cell::new(0));
        attach(&m, peripheral.base, Access::Any(Rc::clone(&count)));
        counters.push((peripheral.name, count));
    }
    assert_eq!(m.run(), Exit::Reset);
    let used: BTreeSet<_> = counters
        .into_iter()
        .filter(|(_, count)| count.get() != 0)
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        used,
        BTreeSet::from([
            "DMA2", "EXTI", "FLASH", "GPIOA", "GPIOB", "GPIOC", "PWR", "RCC", "SYSCFG", "USART1",
            "USART2",
        ])
    );
    // System Control Space is part of the Cortex-M core, outside the
    // board's peripheral descriptors.
    assert!(m
        .registers
        .iter()
        .any(|&(_, addr, _)| (0xe000_e000..0xe000_f000).contains(&addr)));
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn staged_boot_is_independent_of_host_slice_length() {
    // CortexSim executes the delay loop in the image. Change how often the
    // host regains control without changing the loader's instruction stream.
    let trace = |ms| {
        let mut m = Machine::new(stock(), 0, &primary_slot(), &staging_slot(), Host::silent());
        m.chunk_ms = ms;
        assert_eq!(m.run(), Exit::Entry);
        assert!(m.matches(PRIMARY, &staging_slot()));
        (m.pc(), m.bytes(FLAG, SIZE - 0x8000), m.changes, m.debug)
    };
    assert!(
        trace(1) == trace(100),
        "boot outcome depends on host scheduling"
    );
}
