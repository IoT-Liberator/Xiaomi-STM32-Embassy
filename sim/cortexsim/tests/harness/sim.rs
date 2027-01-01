//! One virtual clock, MIIO host and strict register check for every image.
pub use super::miio::MiioLink;
use super::{log::Log, nothing_unmodelled};
use cortexsim_core::{
    cpu::Memory,
    mcu::{Mcu, Stop},
};
use firmware_scenarios::{assembly::ProductBoard, miio::MiioHost};

pub struct Sim {
    pub id: &'static str,
    pub b: ProductBoard,
    pub(super) log: Option<Log>,
}

impl MiioLink for Sim {
    #[track_caller]
    fn run(&mut self, ms: u64) {
        let end = self.b.mcu.ns() + ms * 1_000_000;
        // A 1 KiB RTT ring holds over a millisecond of messages. Read it
        // before it wraps. Images without a log can run to the end at once.
        while self.b.mcu.ns() < end {
            let next = if self.log.is_some() {
                (self.b.mcu.ns() + 1_000_000).min(end)
            } else {
                end
            };
            let stop = self.b.run_until_ns(next);
            if let Some(log) = &mut self.log {
                log.poll(&self.b.mcu.mem);
            }
            assert_eq!(
                stop,
                Stop::Reached,
                "{} stopped at {}",
                self.id,
                self.b.describe(self.b.mcu.cpu.regs.r[15] & !1)
            );
        }
        nothing_unmodelled(&self.b.mcu.sys);
    }

    fn host(&mut self) -> &mut MiioHost {
        &mut self.b.host
    }

    fn now_ms(&self) -> u64 {
        self.b.mcu.ns() / 1_000_000
    }
}

impl Sim {
    pub fn clock(&self) -> u32 {
        self.b.clock()
    }

    pub fn reg(&self, addr: u32) -> u32 {
        let sys = &self.b.mcu.sys;
        sys.p.probe_read(sys, addr, 4)
    }

    pub fn word(&self, addr: u32) -> u32 {
        self.b.mcu.mem.read32(addr)
    }

    pub fn read32(&self, addr: u32) -> u32 {
        // Flash, its alias and SRAM are directly accessible.
        if addr < 0x4000_0000 {
            self.word(addr)
        } else {
            self.reg(addr)
        }
    }
    #[track_caller]
    pub fn property(&mut self, siid: u32, piid: u32, expected: &str) {
        let v = self.get(siid, piid);
        assert_eq!(v, expected, "{} {siid}:{piid}", self.id);
    }
    /// 10 ms steps until the clock is `hz`.
    pub fn wait_for_clock(&mut self, hz: u32, max_ms: u64) -> Result<u64, String> {
        let mut t = 0;
        while t < max_ms {
            self.run(10);
            t += 10;
            if self.clock() == hz {
                return Ok(t);
            }
        }
        Err(format!(
            "clock {} Hz, expected {hz} within {max_ms} ms",
            self.clock()
        ))
    }
    /// Every line since `since`, joined by CR.
    pub fn host_text(&mut self, since: u64) -> String {
        self.host().lines_since("", since).join("\r")
    }
}
