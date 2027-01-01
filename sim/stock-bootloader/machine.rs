//! Execute the linked loader on an STM32F412. Use hardware watchpoints on
//! flash and on the reset vector to observe the handoff without patching code.
//! Peripheral time follows the simulated clocks, including flash busy time.
use super::{host::Host, image::*};
use cortexsim_core::{
    board::Board,
    chip::STM32F412RE,
    cpu::Memory,
    mcu::{Mcu, Stop},
};
use std::{cell::Cell, rc::Rc};

pub const RECORD_ADDR: u32 = 0x2003_fff0;
pub const RCC: u32 = 0x4002_3800;
pub const FLASH: u32 = 0x4002_3c00;
pub const VTOR: u32 = 0xe000_ed08;
pub const SYSTICK: u32 = 0xe000_e010;
pub const USART1: u32 = 0x4001_1000;
pub const USART2: u32 = 0x4000_4400;
const START_ERASE: u32 = (1 << 16) | 2;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Entry,
    Reset,
    Cut,
    Limit,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub erases: Vec<u32>,
    pub inexact: Vec<(u32, u8)>,
    pub writes: Vec<(u32, u8)>,
    pub operations: Vec<Operation>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Erase(u32),
    Program(u32, u8),
}
impl Changes {
    pub fn flags(&self) -> Vec<u8> {
        self.writes
            .iter()
            .filter_map(|&(addr, v)| (addr == FLAG).then_some(v))
            .collect()
    }
    pub fn bytes(&self, lo: u32, hi: u32) -> usize {
        self.writes
            .iter()
            .filter(|(addr, _)| (lo..hi).contains(addr))
            .count()
    }
}
pub struct Machine {
    pub mcu: Mcu,
    pub host: Host,
    pub changes: Changes,
    pub registers: Vec<(u64, u32, u32)>,
    pub debug: Vec<u8>,
    pub stop_at_app: bool,
    pub cut: Option<usize>,
    pub fill: u8,
    pub chunk_ms: u64,
    pub first_poll_record: Option<u32>,
    recovery: bool,
    requested: Rc<Cell<Option<u8>>>,
    pub expect_overlap: bool,
    boot: Vec<u8>,
}
impl Machine {
    pub fn new(boot: &[u8], flag: u8, primary: &[u8], secondary: &[u8], host: Host) -> Self {
        Self::from_flash(&flash(boot, flag, primary, secondary), host)
    }
    pub fn from_flash(bytes: &[u8], host: Host) -> Self {
        assert_eq!(bytes.len(), SIZE);
        let mut mcu = Mcu::new(&STM32F412RE);
        mcu.load(bytes, BASE);
        mcu.sys.p.st.hse_hz.set(16_000_000);
        // Keep the entire peer response queued. The stand-in reads RXNE once
        // per scheduler tick. UART timing itself belongs to the board scenarios.
        mcu.sys.p.st.uart_rx_fifo.set(1 << 1);
        mcu.start_at_vector_table(BASE);
        let mut m = Self {
            mcu,
            host,
            changes: Changes::default(),
            registers: vec![],
            debug: vec![],
            stop_at_app: true,
            cut: None,
            fill: 0,
            chunk_ms: 100,
            first_poll_record: None,
            recovery: false,
            requested: Rc::default(),
            expect_overlap: false,
            boot: bytes[..0x8000].to_vec(),
        };
        m.observe();
        m
    }
    fn observe(&mut self) {
        super::observation::observe_flash(self, Rc::clone(&self.requested));
        self.mcu.sys.watch_writes(Some((0x4000_0000, 0xe010_0000)));
        assert!(self.mcu.sys.swd.add_watch(1, BASE, SIZE as u32) >= 0);
        assert!(self.mcu.sys.swd.add_watch(2, VECTOR + 4, 4) >= 0);
    }
    /// Stop immediately after each USART1 data or FLASH_CR store. The
    /// return stub must leave all flag updates to the loader.
    pub fn observe_recovery(&mut self) {
        assert!(self.host.polls.is_empty());
        for addr in [USART1 + 4, FLASH + 16] {
            assert!(self.mcu.sys.swd.add_watch(1, addr, 4) >= 0);
        }
        self.recovery = true;
    }
    pub fn reboot(&mut self, retain_ram: bool) {
        let data = self.bytes(BASE, SIZE);
        let mut next = Self::from_flash(&data, std::mem::take(&mut self.host));
        next.mcu
            .sys
            .p
            .st
            .uart_instant_tx
            .set(self.mcu.sys.p.st.uart_instant_tx.get());
        next.fill = self.fill;
        next.stop_at_app = self.stop_at_app;
        next.chunk_ms = self.chunk_ms;
        if retain_ram {
            next.mcu.mem.ram.copy_from_slice(&self.mcu.mem.ram)
        } else {
            next.mcu.mem.ram.fill(self.fill)
        }
        *self = next;
    }
    pub fn bytes(&self, addr: u32, n: usize) -> Vec<u8> {
        (0..n)
            .map(|i| self.mcu.mem.read8_raw(addr + i as u32))
            .collect()
    }
    pub fn matches(&self, addr: u32, image: &[u8]) -> bool {
        image
            .iter()
            .enumerate()
            .all(|(i, &b)| self.mcu.mem.read8_raw(addr + i as u32) == b)
    }
    pub fn flag(&self) -> u8 {
        self.mcu.mem.read8_raw(FLAG)
    }
    pub fn pc(&self) -> u32 {
        self.mcu.cpu.regs.r[15] & !1
    }
    pub fn reg(&self, addr: u32) -> u32 {
        self.mcu.mem.read32(addr)
    }
    pub fn ms(&self) -> u64 {
        self.mcu.ns() / 1_000_000
    }
    fn capture_operations(&mut self) {
        for (cycle, addr, value) in self.mcu.sys.take_watched_writes() {
            // The silent recovery test checks that every line is get_down.
            // Read RAM at the instruction writing the first line terminator,
            // independently of UART serialization and host scheduling.
            if self.recovery
                && addr == USART1 + 4
                && value as u8 == b'\r'
                && self.first_poll_record.is_none()
            {
                self.first_poll_record = Some(self.reg(RECORD_ADDR));
            }
            if addr == FLASH + 16 && value & START_ERASE == START_ERASE {
                let sector = (value >> 3) & 15;
                assert!((2..8).contains(&sector));
                self.changes.erases.push(sector);
                self.changes.operations.push(Operation::Erase(sector));
            }
            if addr != USART1 + 4 && addr != USART2 + 4 && addr != FLASH + 16 && addr != FLASH + 12
            {
                self.registers.push((cycle, addr, value));
            }
        }
    }
    pub fn run(&mut self) -> Exit {
        self.run_for(90_000)
    }
    pub fn run_for(&mut self, ms: u64) -> Exit {
        self.run_with_quantum(ms, self.chunk_ms * 1_000_000)
    }

    pub fn run_with_quantum(&mut self, ms: u64, step_ns: u64) -> Exit {
        let end = self.ms() + ms;
        let mut stepping = 0;
        loop {
            let at = self.ms();
            if at >= end {
                return Exit::Limit;
            }
            let until = if stepping > 0 {
                self.mcu.now() + 1
            } else {
                // Coarse schedules keep the millisecond boundaries used by the
                // boot traces. Smaller steps must advance inside a tick.
                let start = if step_ns < 1_000_000 {
                    self.mcu.ns()
                } else {
                    at * 1_000_000
                };
                self.mcu.cycle_at_ns((start + step_ns).min(end * 1_000_000))
            };
            let host = &mut self.host;
            let debug = &mut self.debug;

            let stop = self.mcu.run_until(until, &mut |sys, _| {
                let mut reply = Vec::new();
                {
                    let mut tx = sys.p.st.uart_tx.borrow_mut();
                    debug.extend(tx[2].drain(..).map(|event| event.byte));
                    for sent in tx[1].drain(..) {
                        let ms = sys.p.soc.clocks.borrow().ns(sent.cycle) / 1_000_000;
                        host.on_byte(ms, sent.byte, &mut reply);
                    }
                }
                if !reply.is_empty() {
                    sys.uart_send(1, USART1, &reply)
                        .expect("loader requires USART1");
                }
                Ok(None)
            });
            self.capture_operations();
            if self.recovery && matches!(stop, Stop::Watch(_, 1)) {
                // A data watchpoint stops at the instruction after the store.
                assert!(
                    (BASE..FLAG).contains(&self.pc()),
                    "store outside the loader"
                );
            }
            match stop {
                Stop::Watch(addr, 1)
                    if self.recovery && (addr == USART1 + 4 || addr == FLASH + 16) =>
                {
                    self.mcu.resume_watch();
                }
                Stop::Watch(addr, 1) if (BASE..BASE + SIZE as u32).contains(&addr) => {
                    self.mcu.resume_watch();
                    assert!(
                        addr == FLAG || addr >= PRIMARY,
                        "unexpected write outside slots"
                    );
                    let byte = self.mcu.mem.read8_raw(addr);
                    let request = self.requested.take().expect("unobserved flash store");
                    if request != byte {
                        assert!(
                            self.expect_overlap && addr >= SECONDARY,
                            "inexact programming"
                        );
                        self.changes.inexact.push((addr, request));
                    }
                    self.changes.operations.push(Operation::Program(addr, byte));
                    self.changes.writes.push((addr, byte));
                }
                Stop::Watch(addr, 2) if (VECTOR + 4..VECTOR + 8).contains(&addr) => {
                    self.mcu.resume_watch();
                    if self.stop_at_app {
                        stepping = 48
                    }
                }
                Stop::ResetRequest("SYSRESETREQ") => {
                    self.check();
                    return Exit::Reset;
                }
                Stop::Reached => {}
                _ => panic!("unexpected stop {stop:?} at {} ms", self.ms()),
            }
            if let Some(cut) = self.cut {
                if self.changes.operations.len() >= cut {
                    assert_eq!(self.changes.operations.len(), cut);
                    self.check();
                    return Exit::Cut;
                }
            }
            if stepping > 0 {
                stepping -= 1;
                if self.pc() == word(&self.bytes(VECTOR + 4, 4), 0) & !1 {
                    self.check();
                    return Exit::Entry;
                }
            }
        }
    }
    pub fn check(&self) {
        assert!(self.matches(BASE, &self.boot), "loader sectors changed");
        assert_eq!(self.mcu.sys.strict_errors(), 0);
        assert!(self.requested.get().is_none());
        assert_eq!(
            self.mcu.sys.p.st.flash_programmed.get(),
            self.changes.writes.len() as u64
        );
    }
}

impl Machine {
    /// Stop on entry, or on two identical reset cycles. Retain the trace of
    /// each boot separately so a correct final image cannot hide a prior erase.
    pub fn follow(&mut self) -> Vec<(Exit, Changes)> {
        let mut history = Vec::new();
        let mut previous = None;
        for _ in 0..6 {
            let outcome = self.run();
            assert!(matches!(outcome, Exit::Reset | Exit::Entry), "{outcome:?}");
            history.push((outcome, self.changes.clone()));
            if outcome == Exit::Entry {
                return history;
            }
            let current = (self.bytes(FLAG, SIZE - 0x8000), self.changes.clone());
            if previous.as_ref() == Some(&current) {
                return history;
            }
            previous = Some(current);
            self.reboot(false);
        }
        panic!("no handoff or repeatable reset within six boots");
    }
}
