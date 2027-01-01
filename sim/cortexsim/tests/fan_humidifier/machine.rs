//! CortexSim owns the reset vectors, the radio peer and the application's clock.
//! The ELF has no vector table and only the simulated MCU executes its code.

use super::{boot, ca4_bus};
use cortexsim_core::{
    board::Board,
    chip::STM32F030C8,
    cpu::Memory,
    f0::rcc::CSR_PINRSTF,
    mcu::{Mcu, Stop},
    soc::I2cRef,
};
use firmware_scenarios::elf::Elf;
use std::{fs, path::Path, process::Command, sync::OnceLock};

const MAILBOX: u32 = 0x2000_0100;
const SELECTOR: u32 = MAILBOX;
const MILLIS: u32 = MAILBOX + 4;
const STATUS: u32 = MAILBOX + 8;
const SAMPLE: u32 = MAILBOX + 12;
const STACK_BOTTOM: u32 = 0x2000_0200;
pub(super) const STACK_TOP: u32 = 0x2000_2000;
const PAINT: u32 = 0xa5a5_a5a5;
const RCC: u32 = 0x4002_1000;
const USART1: u32 = 0x4001_3800;
const FRAME_CYCLES: u64 = 10 * 417; // 8N1 at 48 MHz, BRR rounded for 115200 baud

fn probe() -> &'static Elf {
    static ELF: OnceLock<Elf> = OnceLock::new();
    ELF.get_or_init(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let target = "thumbv6m-none-eabi";
        let result = Command::new(env!("CARGO"))
            .current_dir(dir)
            .args([
                "build",
                "--manifest-path",
                "firmware/fan_humidifier/Cargo.toml",
                "--release",
                "--locked",
                "--target",
                target,
                "--target-dir",
                "firmware/fan_humidifier/target",
            ])
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .status()
            .expect("build the STM32F0 probe");
        assert!(result.success(), "failed to build the STM32F0 probe");
        let binary = dir
            .join("firmware/fan_humidifier/target")
            .join(target)
            .join("release/appliance-probe");
        Elf::parse(&fs::read(binary).unwrap()).unwrap()
    })
}

#[derive(Clone, Copy, Debug)]
pub enum Route {
    Pa9Pa10,
    Pb6Pb7,
}

pub struct Machine {
    pub(super) mcu: Mcu,
    pub(super) ca4_bus: Option<ca4_bus::Peer>,
    route: Route,
    i2c2: bool,
    pub(super) capture: bool,
    pub(super) schedule: Option<super::capture::Schedule>,
}

impl Machine {
    pub fn new(selector: u32, route: Route) -> Self {
        let elf = probe();
        let mut mcu = Mcu::new(&STM32F030C8);
        boot::install(&mut mcu, elf);
        mcu.mem.write32(SELECTOR, selector);
        // Keep the bottom 64 bytes of paint outside the stack as a guard.
        // Leave the paint in place across resets to see the deepest write.
        for addr in (STACK_BOTTOM - 64..STACK_TOP).step_by(4) {
            mcu.mem.write32(addr, PAINT);
        }
        mcu.start_at_vector_table(boot::FLASH);
        Self {
            mcu,
            route,
            i2c2: false,
            capture: false,
            schedule: None,
            ca4_bus: None,
        }
    }

    pub fn reset(&mut self) {
        self.restart(CSR_PINRSTF);
    }

    pub(super) fn restart(&mut self, flags: u32) {
        // Leave SRAM untouched. The probe must distinguish a retained
        // observation from a request made in the new session.
        self.i2c2 = false;
        self.capture = false;
        self.schedule = None;
        self.ca4_bus = None;
        self.mcu.system_reset(flags, Some(boot::FLASH));
    }

    pub fn write_input(&mut self, offset: u32, value: u32) {
        assert!(offset < 0xc0 && offset.is_multiple_of(4));
        self.mcu.mem.write32(MAILBOX + offset, value);
    }

    pub fn output(&self, offset: u32) -> u32 {
        assert!(offset < 0xc0 && offset.is_multiple_of(4));
        self.mcu.mem.read32(MAILBOX + offset)
    }

    /// Contiguous untouched bytes below the deepest observed stack write.
    pub fn stack_headroom(&self) -> usize {
        (STACK_BOTTOM..STACK_TOP)
            .step_by(4)
            .take_while(|&addr| self.mcu.mem.read32(addr) == PAINT)
            .count()
            * 4
    }

    pub fn attach_i2c2(&self, address: u8, target: I2cRef) {
        self.mcu.sys.attach_i2c(2, address, target);
    }

    #[track_caller]
    pub fn sample(&mut self, words: &[u32]) {
        // This payload ends at 0x20, immediately before the fault input.
        // Overwrite absent channels even after a reset that retains SRAM.
        let mut sample = [u32::MAX; 5];
        sample[..words.len()].copy_from_slice(words);
        for (index, word) in sample.into_iter().enumerate() {
            self.write_input(0x10 + 4 * index as u32, word);
        }
        self.mcu.mem.write32(SAMPLE, 1);
        self.i2c2 = [super::ZA5.selector, super::ZA5_V18.selector].contains(&self.output(0));
        // Two simulated milliseconds cover both addresses and a complete
        // 100 kHz transfer. This does not advance the radio polling clock.
        self.run_for(96_000);
        assert_eq!(
            self.mcu.mem.read32(SAMPLE),
            0,
            "sensor request still pending"
        );
        assert!(self.mcu.sys.p.st.uart_tx.borrow()[1].is_empty());
    }

    #[track_caller]
    pub fn advance(&mut self, millis: u32, expected: &[u8]) {
        let now = self.mcu.mem.read32(MILLIS);
        self.mcu.mem.write32(MILLIS, now.wrapping_add(millis));
        self.exchange(b"", expected);
    }

    pub(super) fn receive(&mut self, input: &[u8]) {
        let m = &mut self.mcu;
        // Check dispatch to the mapped peripheral. The exchange checks the reply.
        m.sys.p.st.uart_rx.borrow_mut()[1].extend(input);
        assert!(m.sys.p.rx_byte(&m.sys, USART1, 0));
    }

    #[track_caller]
    pub fn exchange(&mut self, input: &[u8], expected: &[u8]) {
        if !input.is_empty() {
            self.receive(input);
        }

        // Allow CPU time for parsing and formatting independently of the
        // virtual application clock. Wire time advances on the MCU clock.
        let bytes = (input.len() + expected.len()) as u64;
        self.run_for(bytes * (FRAME_CYCLES + 1000) + 50_000);
        let m = &self.mcu;
        let tx = std::mem::take(&mut m.sys.p.st.uart_tx.borrow_mut()[1]);
        for pair in tx.windows(2) {
            assert_eq!(
                pair[1].cycle - pair[0].cycle,
                FRAME_CYCLES,
                "USART1 byte spacing"
            );
        }
        let actual: Vec<_> = tx.iter().map(|b| b.byte).collect();
        assert_eq!(
            actual,
            expected,
            "CANDIDATE_REGRESSION selector {}: radio sent {:?}, received {:?}",
            m.mem.read32(SELECTOR),
            String::from_utf8_lossy(input),
            String::from_utf8_lossy(&actual)
        );
    }

    #[track_caller]
    pub(super) fn run_for(&mut self, cycles: u64) {
        let until = self.mcu.now() + cycles;
        if let Some(mut schedule) = self.schedule.take() {
            while schedule.deadline() <= until {
                self.run_to(schedule.deadline());
                schedule.drive(self);
            }
            self.schedule = Some(schedule);
        }
        self.run_to(until);
    }

    #[track_caller]
    fn run_to(&mut self, until: u64) {
        let m = &mut self.mcu;
        let stop = m.run_until(until, &mut |sys, _| {
            if let Some(peer) = &mut self.ca4_bus {
                peer.poll(sys);
            }
            Ok(None)
        });
        assert_eq!(stop, Stop::Reached, "PC={:#x}", m.cpu.regs.r[15]);
        assert_eq!(
            m.sys.p.f0.usart_interruptions[0].get(),
            0,
            "USART1 clock stopped mid-frame"
        );
        assert_eq!(m.cpu.ipsr, 0, "exception trapped, SP={:#x}", m.cpu.sp());
        assert_eq!(m.mem.read32(STATUS), 1, "probe startup or panic");
        assert!((STACK_BOTTOM..=STACK_TOP).contains(&m.cpu.sp()));
        for addr in (STACK_BOTTOM - 64..STACK_BOTTOM).step_by(4) {
            assert_eq!(m.mem.read32(addr), PAINT, "stack guard at {addr:#x}");
        }
        check_peripherals(
            m,
            self.route,
            self.i2c2,
            self.ca4_bus.is_some(),
            self.capture,
        );
        assert!(
            m.sys.strict.errors.borrow().is_empty(),
            "{:?}",
            m.sys.strict.errors
        );
    }
}

// The USART peer works even with an incorrect pin mux. Check the actual GPIO
// registers separately, including the reset state of every non-radio output.
fn check_peripherals(m: &Mcu, route: Route, i2c2: bool, software_i2c: bool, capture: bool) {
    let reg = |addr| m.sys.p.read(&m.sys, addr, 4);
    assert_eq!(m.sys.p.soc.clocks.borrow().current().core_hz, 48_000_000);
    assert_eq!(reg(0x4001_0000) & 3, 3, "SRAM mapped at address zero");
    let gate = match route {
        Route::Pa9Pa10 => 1 << 17,
        Route::Pb6Pb7 => 1 << 18,
    };
    assert_eq!(
        reg(RCC + 0x14),
        0x14 | gate | u32::from(software_i2c) << 18 | u32::from(capture) << 17,
        "AHB: only SRAM, flash and active GPIO ports"
    );
    assert_eq!(reg(RCC + 0x18), 1 << 14 | 1 | u32::from(capture) << 16);
    if capture {
        let tim = 0x4001_4000;
        assert_eq!(reg(tim), 1, "TIM15 running");
        assert_eq!(reg(tim + 0x28), 47, "48 MHz divided to a 1 MHz counter");
        assert_eq!(reg(tim + 0x0c), 0, "no interrupts or DMA");
        assert_eq!(reg(tim + 0x18), 1 << 8, "direct input on CH2");
        assert_eq!(reg(tim + 0x20), 1 << 4, "only input capture enabled");
        assert_eq!(reg(tim + 0x44), 0, "outputs disabled");
    }
    assert_eq!(
        reg(RCC + 0x1c),
        u32::from(i2c2) << 22,
        "APB1: no timers or unrelated devices"
    );
    if i2c2 {
        let i2c = 0x4000_5800;
        assert_eq!(reg(i2c), 1, "I2C2 enabled without interrupts or DMA");
        // At 48 MHz, four kernel clocks per tick and 59 + 60 ticks
        // plus four synchronizer clocks produce the 100 kHz model bus.
        let timing = reg(i2c + 0x10);
        assert_eq!((timing >> 28) + 1, 4);
        assert_eq!(((timing >> 8) & 0xff) + 1, 59);
        assert_eq!((timing & 0xff) + 1, 60);
        assert_eq!((timing >> 16) & 0xff, 0xe3, "SCL and SDA delays");
        assert_eq!(
            reg(i2c + 0x18),
            1,
            "I2C2 idle with all transfer flags cleared except TXE"
        );
    }
    assert_eq!(reg(USART1), 0x0d, "USART1 UE, RE and TE");
    assert_eq!(reg(USART1 + 4), 0, "one stop bit");
    assert_eq!(reg(USART1 + 8), 0, "no DMA or flow control");
    assert_eq!(reg(USART1 + 0x0c), 417, "115200 baud");
    assert_eq!(
        reg(USART1 + 0x1c) & 0x6f,
        0x40,
        "TX complete, RX empty and no errors"
    );
    assert!(m.sys.p.st.uart_rx.borrow()[1].is_empty());

    let ports = m.sys.p.st.ports.borrow();
    for index in [0, 1, 2, 3, 5] {
        if index == 1 && software_i2c {
            ca4_bus::check_released(&m.sys);
            continue;
        }
        let port = ports[index];
        let mut mode = if index == 0 { 0x2800_0000 } else { 0 }; // SWD on PA13/14
        let mut af = [0; 2];
        match (index, route) {
            (0, Route::Pa9Pa10) => {
                mode |= 2 << 18 | 2 << 20;
                af[1] = 1 << 4 | 1 << 8;
            }
            (1, Route::Pb6Pb7) => mode |= 2 << 12 | 2 << 14, // AF0
            _ => {}
        }
        if index == 0 && capture {
            mode |= 2 << 6; // PA3 AF0, TIM15_CH2 input
        }
        let open_drain = if index == 1 && i2c2 {
            mode |= 2 << 20 | 2 << 22; // PB10, PB11
            af[1] = 1 << 8 | 1 << 12;
            1 << 10 | 1 << 11
        } else {
            0
        };
        assert_eq!(port.otyper, open_drain, "GPIO {index} OTYPER");
        assert_eq!(port.moder, mode, "GPIO {index} MODER");
        assert_eq!(port.afr, af, "GPIO {index} AFR");
        assert_eq!(port.odr, 0, "GPIO {index} ODR");
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        eprintln!(
            "STM32F0 stack: selector={} headroom={} bytes",
            self.output(0),
            self.stack_headroom()
        );
    }
}
