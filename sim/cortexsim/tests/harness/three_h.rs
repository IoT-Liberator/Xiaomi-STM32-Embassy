//! The 3H for a scenario: the board around the firmware image, what can be done to
//! it and what can be seen of it. `any_board` has it as one of the five.

use super::{image, nothing_unmodelled};
pub use super::miio::MiioLink;
use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::Stop;
use cortexsim_purifier::board::{Board, Options};
use cortexsim_purifier::defmt::Table;
use cortexsim_purifier::devices::fan::FanParams;
use cortexsim_purifier::elf::{Elf, Segment};
use cortexsim_purifier::miio::MiioHost;

pub struct Sim {
    pub b: Board,
    table: Table,
    rtt: Rtt,
}

/// The log as a debug probe reads it, from a ring buffer in RAM.
struct Rtt {
    at: u32,
    read: u32,
    bytes: Vec<u8>,
}

impl Rtt {
    /// Take what is new. The application must have started its log.
    fn poll(&mut self, mem: &impl Memory) {
        // The control block: a mark of 16 bytes, two counts, then the first
        // channel with its name, buffer, size, write and read positions.
        if mem.read32(self.at) != u32::from_le_bytes(*b"SEGG") {
            self.read = 0;
            return;
        }
        let word = |i: u32| mem.read32(self.at + 24 + 4 * i);
        let (buffer, size, write) = (word(1), word(2), word(3));
        while self.read != write && write < size {
            self.bytes.push(mem.read8(buffer + self.read));
            self.read = (self.read + 1) % size;
        }
    }
}

/// A board with no host on the MIIO link.
pub fn prepare() -> Sim {
    prepare_with(|o| o.host_step_ms = 0)
}

/// The MIIO host answers every 20 ms.
pub fn prepare_link() -> Sim {
    prepare_with(|_| {})
}

/// Its settings memory is that of a unit that was on, unless the scenario brings its own.
pub fn prepare_with(f: impl FnOnce(&mut Options)) -> Sim {
    let symbols = image::elf("mb3");
    let mut o = Options { fan: FanParams::bench_3h(), ..Options::default() };
    f(&mut o);
    let mut elf = Elf::parse(&symbols).expect("ELF");
    if let Some(data) = image::file() {
        elf.segments = vec![Segment { paddr: SLOT, data }];
    }
    let at = |name: &str| elf.symbols.iter().find(|s| s.2 == name).map(|s| s.0);
    let rtt = Rtt { at: at("_SEGGER_RTT").expect("the image has no log"), read: 0, bytes: vec![] };
    let used = o.eeprom.is_none();
    let b = Board::from_image(elf, SLOT + 0x200, o).expect("board");
    if used {
        store_word(&b, POWER_WORD, 1);
    }
    Sim { b, table: Table::from_elf(&symbols).expect("log messages"), rtt }
}

/// Where the settings memory keeps on or off.
pub const POWER_WORD: usize = 0x01E0;

fn store_word(b: &Board, at: usize, value: u32) {
    for (i, byte) in value.to_le_bytes().into_iter().enumerate() {
        b.ee.borrow_mut().poke(at + i, byte);
    }
}

/// Where the packed file goes, header first.
const SLOT: u32 = 0x0800_C000;

impl MiioLink for Sim {
    /// Run `ms` of virtual time; the run must not stop early or touch
    /// anything unmapped/unmodelled.
    fn run(&mut self, ms: u64) {
        let end = self.b.mcu.ns() + ms * 1_000_000;
        let mut st = Stop::Reached;
        // The log buffer holds 1 KiB, much more than a millisecond's.
        while st == Stop::Reached && self.b.mcu.ns() < end {
            st = self.b.run_until_ns((self.b.mcu.ns() + 1_000_000).min(end));
            self.rtt.poll(&self.b.mcu.mem);
        }
        assert_eq!(st, Stop::Reached, "stopped: {st:?} at {}", self.b.describe(self.b.mcu.cpu.regs.r[15] & !1));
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
    pub fn clock(&self) -> u32 {
        self.b.fan.borrow().clock_hz()
    }
    pub fn episodes(&self) -> u64 {
        self.b.fan.borrow().run_episodes
    }
    pub fn pulses(&self) -> u64 {
        self.b.fan.borrow().fg_pulses
    }
    pub fn now_us(&self) -> u64 {
        self.b.now_us()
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
        Err(format!("clock {} Hz, expected {hz} within {max_ms} ms", self.clock()))
    }
    pub fn read32(&self, addr: u32) -> u32 {
        let sys = &self.b.mcu.sys;
        // Code space (flash, its alias) and SRAM: memory; the rest: the bus.
        if addr < 0x4000_0000 {
            self.b.mcu.mem.read32(addr)
        } else {
            sys.p.probe_read(sys, addr, 4)
        }
    }
    /// A debugger write: SRAM directly, flash as a debug load (the
    /// interface's program sequence is bypassed), the rest through the bus.
    pub fn write32(&mut self, addr: u32, v: u32) {
        if (0x2000_0000..0x4000_0000).contains(&addr) {
            self.b.mcu.mem.write32(addr, v);
        } else if addr < 0x2000_0000 {
            self.b.mcu.load(&v.to_le_bytes(), addr);
        } else {
            let sys = &self.b.mcu.sys;
            sys.p.probe_write(sys, addr, 4, v);
        }
    }
    pub fn write8(&mut self, addr: u32, v: u8) {
        if addr < 0x2000_0000 {
            self.b.mcu.load(&[v], addr);
        } else {
            self.b.mcu.mem.write8(addr, v);
        }
    }
    pub fn read8(&self, addr: u32) -> u8 {
        self.b.mcu.mem.read8(addr)
    }
    pub fn symbol(&self, name: &str) -> u32 {
        self.b.elf.symbol(name).unwrap_or_else(|| panic!("no symbol {name}"))
    }
    /// The log so far, decoded.
    pub fn log(&self) -> Vec<String> {
        self.table.decode_stream(&self.rtt.bytes)
    }
    pub fn log_contains(&self, text: &str) -> bool {
        self.log().iter().any(|l| l.contains(text))
    }
    /// Short and long presses the firmware logged, of the touch key and the button.
    pub fn key_counts(&self) -> [u32; 4] {
        let log = self.log();
        ["touch: short", "touch: long", "button: short", "button: long"]
            .map(|key| log.iter().filter(|l| l.contains(key)).count() as u32)
    }

    // MIIO host ----------------------------------------------------------

    /// Whether the 91:3 fault mask ever had `bit` (reports or reads), with
    /// a fresh read.
    pub fn fault_seen(&mut self, bit: u32) -> bool {
        let _ = self.get(91, 3);
        self.b.host.values_since(91, 3, 0).iter().any(|m| m.parse::<u32>().is_ok_and(|v| v & bit != 0))
    }

    /// The host stops (or resumes) answering.
    pub fn host_silent(&mut self, silent: bool) {
        self.b.host.silent = silent;
    }
    /// Bytes into USART1 as they are.
    pub fn usart1_write(&mut self, bytes: &[u8]) {
        let sys = self.b.mcu.sys.clone();
        sys.p.f4.uart_rx.borrow_mut()[1].extend(bytes.iter().copied());
        sys.p.rx_byte(&sys, 0x4001_1000, 0);
    }
    /// Every line since `since`, joined by CR.
    pub fn host_text(&self, since: u64) -> String {
        self.b.host.lines_since("", since).join("\r")
    }
    /// Write `text` and a CR to the MCU outside the exchange.
    pub fn host_write_raw(&mut self, text: &str) {
        self.usart1_write(&[text.as_bytes(), b"\r"].concat());
    }

    // Keys -----------------------------------------------------------------

    /// Presses recognised over `ms` (host running), as (key, long).
    pub fn observe_keys(&mut self, ms: u64) -> Vec<(u32, bool)> {
        let before = self.key_counts();
        self.run(ms);
        key_events_between(before, self.key_counts())
    }
    pub fn touch(&mut self, on: bool) {
        self.b.set_touch(on);
    }
    pub fn button(&mut self, pressed: bool) {
        self.b.set_button(pressed);
    }

    // Outputs ----------------------------------------------------------------

    /// The buzzer pin toggles (TIM8_CH3 on PC8 carries a tone).
    pub fn buzzer_sounding(&self) -> bool {
        self.b.buzzer.borrow().toggling()
    }
    /// A sample every `step` ms over `ms`.
    pub fn sample_buzzer(&mut self, ms: u64, step: u64) -> Vec<bool> {
        let mut v = vec![];
        let mut t = 0;
        while t < ms {
            self.run(step);
            t += step;
            v.push(self.buzzer_sounding());
        }
        v
    }
    pub fn pin_out(&self, port: u8, pin: u8) -> bool {
        (self.read32(0x4002_0000 + 0x400 * port as u32 + 0x14) >> pin) & 1 != 0
    }

    /// An interrupt request line held asserted or released from outside.
    pub fn irq_line(&self, line: u16, level: bool) {
        let sys = &self.b.mcu.sys;
        sys.p.f4.irq_level(sys, line, 0xF000_0000 | line as u32, level);
    }

    /// Execute one instruction (with any exception entry it leads to).
    pub fn step(&mut self) {
        self.b.mcu.step();
    }

    /// The core's PC (without the Thumb bit).
    pub fn pc(&self) -> u32 {
        self.b.mcu.cpu.regs.r[15] & !1
    }

    /// The firmware asked for a system reset since the start.
    pub fn reset_requested(&self) -> bool {
        !self.b.reset_log.is_empty()
    }

    /// The core was reset (VTOR and TIM5 ARR back at their reset values), and the
    /// reset log here says it was the firmware's request.
    pub fn reset_should_have_been_requested(&self, msg: &str) {
        assert!(self.reset_requested(), "{msg} (no reset in the log)");
        assert_eq!(self.read32(0xE000_ED08), 0, "{msg} (VTOR)");
        assert_eq!(self.read32(0x4000_0C2C), 0xFFFF_FFFF, "{msg} (TIM5 ARR)");
    }

    /// On a machine prepared without a host: answer from here on, ignoring what was
    /// sent before.
    pub fn host_start(&mut self) {
        if self.b.opts.host_step_ms == 0 {
            self.b.opts.host_step_ms = 20;
        }
        self.host_silent(false);
        self.b.host_skip();
    }
}

pub fn key_events_between(before: [u32; 4], after: [u32; 4]) -> Vec<(u32, bool)> {
    let mut v = vec![];
    for i in 0..4 {
        for _ in 0..after[i].saturating_sub(before[i]) {
            v.push(((i / 2) as u32, i % 2 == 1));
        }
    }
    v
}

/// The first fan start may take up to 3000 ms:
/// the firmware reads the 8 KiB EEPROM twice before it runs the motor, at
/// 100 kHz (about 1.9 s), while the boot logo takes about 0.4 s of the same time
/// (CortexSim's docs/SCENARIO_TIMING.md, `safety.rs`). Only waits for the first start use
/// it; a scenario's own limit is kept when it is larger.
pub const FIRST_START_MS: u64 = 3000;

/// Fan clocks of the image, Hz: a quarter of the speed in rpm.
pub mod hz {
    /// Auto with the simulated sensor at rest, corrected to 50 µg/m³.
    pub const AUTO: u32 = 192;
    /// Sleep, also Auto in clean air and without a reading.
    pub const LOWEST: u32 = 97;
    /// Manual levels 1 to 3.
    pub const MANUAL: [u32; 3] = [192, 400, 475];
}
