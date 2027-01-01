//! Direct probes and stimulus for tests that use a concrete CortexSim peripheral.
//! Register access and time advancement live in sim.rs.
use super::{
    endless_loop,
    sim::{MiioLink, Sim},
};
use cortexsim_core::board::Board;
use cortexsim_core::cpu::Memory;
use cortexsim_core::peripherals::nvic::irq::HARD_FAULT;

impl Sim {
    /// Enter the HardFault exception at the fault point. Replacing only the PC
    /// would leave the interrupted instruction's IT state and stack selection active.
    pub fn fault(&mut self) {
        let mcu = &mut self.b.mcu;
        mcu.cpu.raise_sync(&mcu.sys, &mut mcu.mem, HARD_FAULT);
    }

    /// One of the 4 and 4 Pro, which have most in common.
    pub fn is_4_or_4_pro(&self) -> bool {
        matches!(self.id, "mb5" | "vb4")
    }
    /// The pin is high.
    pub fn level(&self, pin: (u8, u8)) -> bool {
        self.b.mcu.sys.p.st.level(pin.0, pin.1)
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
        assert_eq!(
            self.reg(self.timer()) & 1 != 0,
            running,
            "{} fan timer",
            self.id
        );
    }
    pub fn saved(&self, addr: usize) -> u8 {
        self.b.ee.borrow().peek(addr)
    }
    /// The program goes on in an endless loop, at the level where it is.
    pub fn hang(&mut self) {
        self.b.mcu.cpu.regs.r[15] = endless_loop(&mut self.b.mcu.mem);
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
        self.b
            .elf
            .symbol(name)
            .unwrap_or_else(|| panic!("no symbol {name}"))
    }
    /// The log so far, decoded.
    pub fn log(&self) -> Vec<String> {
        self.log.as_ref().expect("firmware log").lines()
    }
    pub fn log_contains(&self, text: &str) -> bool {
        self.log().iter().any(|l| l.contains(text))
    }
    /// Short and long presses the firmware logged, of the touch key and the button.
    pub fn key_counts(&self) -> [u32; 4] {
        let log = self.log();
        [
            "touch: short",
            "touch: long",
            "button: short",
            "button: long",
        ]
        .map(|key| log.iter().filter(|l| l.contains(key)).count() as u32)
    }

    // MIIO host ----------------------------------------------------------

    /// Whether the 91:3 fault mask ever had `bit` (reports or reads), with
    /// a fresh read.
    pub fn fault_seen(&mut self, bit: u32) -> bool {
        let _ = self.get(91, 3);
        self.b
            .host
            .values_since(91, 3, 0)
            .iter()
            .any(|m| m.parse::<u32>().is_ok_and(|v| v & bit != 0))
    }

    /// The host stops (or resumes) answering.
    pub fn host_silent(&mut self, silent: bool) {
        self.b.host.silent = silent;
    }
    /// Send a line on the radio UART at the time chosen by the scenario.
    pub fn host_write_raw(&mut self, text: &str) {
        self.host_write_bytes(format!("{text}\r").as_bytes());
    }

    /// Inject an exact byte sequence on the fitted radio port, without framing.
    pub fn host_write_bytes(&mut self, bytes: &[u8]) {
        let link = self.b.product.miio;
        self.b
            .mcu
            .sys
            .uart_send(link, self.b.product.uart_base(link), bytes)
            .expect("radio UART");
    }

    /// Bytes still waiting for the USART to begin a frame.
    pub fn radio_bytes_queued(&self) -> usize {
        self.b.mcu.sys.p.st.uart_rx.borrow()[self.b.product.miio].len()
    }

    // Keys -----------------------------------------------------------------

    /// Presses recognised over `ms` (host running), as (key, long).
    pub fn observe_keys(&mut self, ms: u64) -> Vec<(u32, bool)> {
        let before = self.key_counts();
        self.run(ms);
        key_events_between(before, self.key_counts())
    }
    pub fn touch(&mut self, on: bool) {
        self.b.set_dedicated_touch(on);
    }
    pub fn button(&mut self, pressed: bool) {
        self.b.set_key(0, pressed);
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
        sys.p
            .soc
            .irq_level(sys, line, 0xF000_0000 | line as u32, level);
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
