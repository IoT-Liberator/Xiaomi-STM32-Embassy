//! The Elite, 4, 4 Pro and Smartmi for a scenario: one simulated board around the packed
//! file, and what is the same for the four of them. The model is named by its id: `meb1`,
//! `mb5`, `vb4`, `za1`. `any_board` has them together with the 3H.

pub use super::miio::MiioLink;
use super::{endless_loop, image, nothing_unmodelled};
use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::Stop;
use cortexsim_purifier::miio::MiioHost;
use cortexsim_purifier::product::{Product, ProductBoard, ProductOptions};

pub struct Sim {
    pub b: ProductBoard,
    pub id: &'static str,
}

/// The EEPROM blank, with the marker on the 4 and 4 Pro;
/// the particle sensor sends only what the scenario injects.
pub fn start(id: &str) -> Sim {
    start_with(id, |o| o.pms_period_ms = 0)
}

pub fn start_with(id: &str, f: impl FnOnce(&mut ProductOptions)) -> Sim {
    let p = Product::by_id(id).unwrap();
    // The sensor sleeps until the firmware raises its line, as on a unit.
    let mut o = ProductOptions { pms_control: true, ..Default::default() };
    f(&mut o);
    Sim { b: image::board(p, o), id: p.id }
}

/// With a filter tag.
pub fn start_with_tag(id: &str, f: impl FnOnce(&mut ProductOptions)) -> Sim {
    start_with(id, |o| {
        o.filter_tag = true;
        f(o);
    })
}

impl MiioLink for Sim {
    /// The run must not stop early or touch anything unmapped
    /// or unmodelled.
    #[track_caller]
    fn run(&mut self, ms: u64) {
        let st = self.b.run_ms(ms);
        let pc = self.b.mcu.cpu.regs.r[15] & !1;
        assert_eq!(st, Stop::Reached, "{} stopped at {}", self.id, self.b.describe(pc));
        nothing_unmodelled(&self.b.mcu.sys);
    }
    fn host(&mut self) -> &mut MiioHost {
        &mut self.b.host
    }
    fn now_ms(&self) -> u64 {
        self.b.now_ms()
    }
}

impl Sim {
    /// One of the 4 and 4 Pro, which have most in common.
    pub fn is_4_or_4_pro(&self) -> bool {
        matches!(self.id, "mb5" | "vb4")
    }
    #[track_caller]
    pub fn property(&mut self, siid: u32, piid: u32, expected: &str) {
        let v = self.get(siid, piid);
        assert_eq!(v, expected, "{} {siid}:{piid}", self.id);
    }
    pub fn reg(&self, addr: u32) -> u32 {
        let sys = &self.b.mcu.sys;
        sys.p.probe_read(sys, addr, 4)
    }
    /// A word of flash or RAM.
    pub fn word(&self, addr: u32) -> u32 {
        self.b.mcu.mem.read32(addr)
    }
    /// The pin is high.
    pub fn level(&self, pin: (u8, u8)) -> bool {
        self.b.mcu.sys.p.f4.level(pin.0, pin.1)
    }
    /// The clock of the fan in Hz, a quarter of its speed in rpm.
    pub fn clock(&self) -> u32 {
        self.b.fan.borrow().clock_hz()
    }
    /// What each reset so far was asked by.
    pub fn resets(&self) -> Vec<&'static str> {
        self.b.reset_log.iter().map(|r| r.1).collect()
    }
    /// The timer that clocks the fan.
    pub fn timer(&self) -> u32 {
        match self.id {
            "meb1" => 0x4000_0400,
            "vb4" => 0x4000_0800,
            _ => 0x4000_0000,
        }
    }
    #[track_caller]
    pub fn motor(&self, running: bool) {
        assert_eq!(self.reg(self.timer()) & 1 != 0, running, "{} fan timer", self.id);
    }
    pub fn saved(&self, addr: usize) -> u8 {
        self.b.ee.borrow().peek(addr)
    }
    /// The program goes on in an endless loop, at the level where it is.
    pub fn hang(&mut self) {
        self.b.mcu.cpu.regs.r[15] = endless_loop(self.id, &mut self.b.mcu.mem);
    }
}
