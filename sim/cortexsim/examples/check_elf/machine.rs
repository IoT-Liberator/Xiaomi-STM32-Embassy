//! Execute the linked Thumb code with CortexSim. A passive register file
//! isolates the values programmed by firmware from elapsed time. Only
//! oscillator readiness, bus pull-ups, UART idle and GPIO latches are supplied.
//! The application scenarios exercise the scheduled peripheral models.
use super::{
    linked,
    profile::{Profile, I1, I2},
};
use cortexsim_core::{cpu::Memory, mcu::Mcu, peripherals::Peripheral, system::System};
use cortexsim_purifier::elf::Elf;
use std::{cell::RefCell, collections::HashMap, fs, path::Path, rc::Rc};

const MMIO: u32 = 0x40000000;
const VTOR: u32 = 0xe000ed08;
const INIT: &str = "purifier_boards::init::init";
const RETURN: u32 = 0x08000000;
type Words = HashMap<u32, u32>;

struct Registers {
    profile: &'static Profile,
    words: Rc<RefCell<Words>>,
}

impl Registers {
    fn install(mcu: &Mcu, p: &'static Profile) -> Rc<RefCell<Words>> {
        let mut words = Words::from([(p.rcc(), 0x83)]);
        let gpio = p.gpio();
        if p.f4() {
            words.insert(p.rcc() + 4, 0x24003010);
            words.insert(gpio + 0x410, 3 << p.i2c1_pin);
            words.insert(gpio + 0x010, 1 << 8);
            words.insert(gpio + 0x810, 1 << 9);
        } else {
            for port in (gpio..gpio + 0x1000).step_by(0x400) {
                words.insert(port, 0x44444444);
                words.insert(port + 4, 0x44444444);
            }
            let mut sda_scl = 0;
            for &(bus, _) in p.i2c {
                sda_scl |= match bus {
                    I1 => 3 << 6,
                    I2 => 3 << 10,
                    _ => unreachable!(),
                };
            }
            words.insert(gpio + 0x408, sda_scl);
        }
        let words = Rc::new(RefCell::new(words));
        let registers = Self {
            profile: p,
            words: Rc::clone(&words),
        };
        mcu.sys
            .p
            .bus
            .borrow_mut()
            .register(MMIO, MMIO + 0x100000, false, Box::new(registers));
        words
    }
}

impl Peripheral for Registers {
    fn read(&mut self, _: &System, offset: u32) -> u32 {
        let p = self.profile;
        let addr = MMIO + offset;
        let words = self.words.borrow();
        let value = words.get(&addr).copied().unwrap_or_default();
        if addr == p.rcc() {
            (value & !0x2a020002) | ((value & 0x15010001) << 1)
        } else if p.f4() && addr == p.rcc() + 0x74 {
            (value & !2) | ((value & 1) << 1)
        } else if addr == p.clock_config() {
            (value & !12) | ((value & 3) << 2)
        } else if addr == 0x40007004 {
            words.get(&0x40007000).copied().unwrap_or_default() & 0x30000
        } else if p.uart_brr.iter().any(|&(uart, _)| addr == uart) {
            0xc0
        } else {
            value
        }
    }

    fn write(&mut self, _: &System, offset: u32, value: u32) {
        let addr = MMIO + offset;
        let p = self.profile;
        let mut words = self.words.borrow_mut();
        let bsrr = if p.f4() { 24 } else { 16 };
        if (p.gpio()..p.gpio() + 0x1000).contains(&addr) && addr % 0x400 == bsrr {
            let latch = words.entry(addr - 4).or_default();
            *latch = (*latch | (value & 0xffff)) & !(value >> 16);
            for name in p.inactive.split_whitespace() {
                let (port, i) = p.pin(name);
                if addr == port + bsrr {
                    assert_eq!(value & (1 << i), 0, "energized {name}");
                }
            }
        }
        if addr == p.exti() + 20 {
            *words.entry(addr).or_default() &= !value;
        } else {
            words.insert(addr, value);
        }
    }
}

pub struct Probe {
    pub profile: &'static Profile,
    pub motor: u32,
    pub symbols: HashMap<String, u32>,
    mcu: Mcu,
    words: Rc<RefCell<Words>>,
}

impl Probe {
    pub fn boot(p: &'static Profile, path: &Path, nm: &Path) -> Self {
        let bytes = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let elf = Elf::parse(&bytes).unwrap();
        let mut mcu = Mcu::new(p.chip);
        let words = Registers::install(&mcu, p);
        for segment in elf.segments {
            mcu.load(&segment.data, segment.paddr);
        }
        let symbols = linked::symbols(nm, path);
        assert_eq!(mcu.mem.read32(p.vectors + 4), elf.entry);
        if let Some(early) = p.early_vectors {
            assert_eq!(mcu.mem.read32(early + 4), symbols["__early_reset"] | 1);
        }
        mcu.start_at_vector_table(p.early_vectors.unwrap_or(p.vectors));
        // Inject selected interrupts synchronously after init.
        mcu.cpu.deliver_irqs = false;
        let mut probe = Self {
            profile: p,
            mcu,
            symbols,
            words,
            motor: 0,
        };
        probe.run_to(probe.symbols[INIT], 2_000_000);
        if p.early_vectors.is_some() {
            assert_eq!(probe.rd(VTOR), p.vectors);
        }
        // R0 points at the caller's return buffer for Ports.
        probe.motor = probe.mcu.cpu.regs.r[0] + linked::motor_offset(&bytes);
        let return_pc = probe.mcu.cpu.regs.r[14] & !1;
        probe.run_to(return_pc, 2_000_000);
        assert_eq!(
            probe.rd(p.deadline) & 1,
            0,
            "deadline armed before first drive"
        );
        probe
    }

    fn pc(&self) -> u32 {
        self.mcu.cpu.regs.r[15] & !1
    }

    fn step(&mut self) {
        let m = &mut self.mcu;
        m.sys.take_resched();
        let done = m.cpu.run(&m.sys, &mut m.mem, 1);
        assert_eq!(
            done, 1,
            "CPU stopped at {:#x}: {:?}",
            m.cpu.regs.r[15], m.cpu.fault
        );
    }

    fn run_to(&mut self, target: u32, budget: usize) {
        for _ in 0..budget {
            if self.pc() == target {
                return;
            }
            self.step();
        }
        assert_eq!(self.pc(), target, "instruction budget exhausted");
    }

    pub fn rd(&self, addr: u32) -> u32 {
        self.mcu.mem.read32(addr)
    }

    /// Inject pending edges as the external lines would. Only a guest
    /// write of ones to EXTI_PR can acknowledge them.
    pub fn raise_edges(&self, edges: u32) {
        self.words
            .borrow_mut()
            .insert(self.profile.exti() + 20, edges);
    }

    pub fn wr(&mut self, addr: u32, value: u32) {
        self.mcu.mem.write32(addr, value);
    }

    pub fn call(&mut self, name: &str, r0: u32, r1: u32) -> u32 {
        let regs = &mut self.mcu.cpu.regs.r;
        regs[0] = r0;
        regs[1] = r1;
        regs[14] = RETURN | 1;
        regs[15] = self.symbols[name] | 1;
        self.run_to(RETURN, 100_000);
        self.mcu.cpu.regs.r[0]
    }

    pub fn expire(&mut self, handler: &str) {
        self.mcu.cpu.regs.r[14] = RETURN | 1;
        self.mcu.cpu.regs.r[15] = self.symbols[handler] | 1;
        for _ in 0..100_000 {
            self.step();
            assert_ne!(self.pc(), RETURN, "deadline handler returned");
        }
    }

    // Restore the running motor between independent contact tests. Synchronous
    // calls return in thread mode with no exception frame outstanding.
    pub fn isolated(&mut self, case: impl FnOnce(&mut Self)) {
        let regs = self.mcu.cpu.regs;
        let ram = self.mcu.mem.ram.clone();
        let words = self.words.borrow().clone();
        case(self);
        self.mcu.cpu.regs = regs;
        self.mcu.mem.ram = ram;
        *self.words.borrow_mut() = words;
    }
}
