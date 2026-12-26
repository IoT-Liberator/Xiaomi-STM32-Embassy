//! CortexSim owns the reset vectors, the radio peer and the application's clock.
//! The ELF has no vector table and only the simulated MCU executes its code.

use cortexsim_core::{
    chip::STM32F030C8,
    cpu::Memory,
    f0::rcc::CSR_PINRSTF,
    f4::I2cRef,
    mcu::{Mcu, Stop},
};
use cortexsim_purifier::elf::Elf;
use std::{fs, path::Path, process::Command, sync::OnceLock};

const FLASH: u32 = 0x0800_0000;
const SELECTOR: u32 = 0x2000_0000;
const MILLIS: u32 = 0x2000_0004;
const STATUS: u32 = 0x2000_0008;
const SAMPLE: u32 = 0x2000_000c;
const PAYLOAD: u32 = 0x2000_0010;
const STACK_BOTTOM: u32 = 0x2000_0100;
const STACK_TOP: u32 = 0x2000_2000;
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
                "../f0/Cargo.toml",
                "--release",
                "--locked",
                "--target",
                target,
                "--target-dir",
                "../f0/target",
            ])
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .status()
            .expect("build the F0 probe");
        assert!(result.success(), "failed to build the F0 probe");
        let binary = dir
            .join("../f0/target")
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
    mcu: Mcu,
    route: Route,
    i2c2: bool,
}

impl Machine {
    pub fn new(selector: u32, route: Route) -> Self {
        let elf = probe();
        let mut mcu = Mcu::new(&STM32F030C8);
        for segment in &elf.segments {
            assert!(segment.paddr >= FLASH + 0x2000);
            assert!(
                u64::from(segment.paddr) + segment.data.len() as u64 <= u64::from(FLASH) + 65536
            );
            mcu.load(&segment.data, segment.paddr);
        }

        // ARMv6-M fetches vectors through the flash alias at zero. Point all
        // unexpected exceptions at a Thumb self-branch so IPSR retains the cause.
        let trap = FLASH + 4 * (16 + 32);
        let mut vectors = [trap | 1; 16 + 32];
        vectors[0] = STACK_TOP;
        vectors[1] = elf.entry | 1;
        mcu.load(
            &vectors
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
            FLASH,
        );
        mcu.load(&0xe7fe_u16.to_le_bytes(), trap);
        mcu.mem.write32(SELECTOR, selector);
        mcu.mem.write32(MILLIS, 0);
        // The last 64 bytes of the peer's reserved page guard its mailbox.
        mcu.load(&[0xa5; 64], STACK_BOTTOM - 64);
        mcu.start_at_vector_table(FLASH);
        Self {
            mcu,
            route,
            i2c2: false,
        }
    }

    pub fn reset(&mut self) {
        // NRST retains SRAM. Clear only the peer's clock and ready flag so
        // the next handshake must come from fresh application state.
        self.mcu.mem.write32(MILLIS, 0);
        self.mcu.mem.write32(STATUS, 0);
        self.i2c2 = false;
        self.mcu.system_reset(CSR_PINRSTF, Some(FLASH));
    }

    pub fn attach_i2c2(&self, address: u8, target: I2cRef) {
        self.mcu.sys.p.f4.i2c_devs.borrow_mut()[2].push((address, target));
    }

    #[track_caller]
    pub fn sample(&mut self, words: &[u32]) {
        for (index, word) in words.iter().enumerate() {
            self.mcu.mem.write32(PAYLOAD + 4 * index as u32, *word);
        }
        self.mcu.mem.write32(SAMPLE, 1);
        self.i2c2 = self.mcu.mem.read32(SELECTOR) == super::ZA5.selector;
        // Two simulated milliseconds cover both addresses and a complete
        // 100 kHz transfer. This does not advance the radio polling clock.
        self.run_for(96_000);
        assert_eq!(
            self.mcu.mem.read32(SAMPLE),
            0,
            "sensor request still pending"
        );
        assert!(self.mcu.sys.p.f4.uart_tx.borrow()[1].is_empty());
    }

    #[track_caller]
    pub fn advance(&mut self, millis: u32, expected: &[u8]) {
        let now = self.mcu.mem.read32(MILLIS);
        self.mcu.mem.write32(MILLIS, now + millis);
        self.exchange(b"", expected);
    }

    #[track_caller]
    pub fn exchange(&mut self, input: &[u8], expected: &[u8]) {
        let m = &mut self.mcu;
        if !input.is_empty() {
            m.sys.p.f4.uart_rx.borrow_mut()[1].extend(input);
            assert!(m.sys.p.rx_byte(&m.sys, USART1, 0));
        }

        // Allow CPU time for parsing and formatting independently of the
        // virtual application clock. Wire time advances on the MCU clock.
        let bytes = (input.len() + expected.len()) as u64;
        self.run_for(bytes * (FRAME_CYCLES + 1000) + 50_000);
        let m = &self.mcu;
        let tx = std::mem::take(&mut m.sys.p.f4.uart_tx.borrow_mut()[1]);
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
            "selector {}: radio sent {:?}, received {:?}",
            m.mem.read32(SELECTOR),
            String::from_utf8_lossy(input),
            String::from_utf8_lossy(&actual)
        );
    }

    #[track_caller]
    fn run_for(&mut self, cycles: u64) {
        let m = &mut self.mcu;
        let until = m.now() + cycles;
        let stop = m.run_until(until, &mut |_, _| Ok(None));
        assert_eq!(stop, Stop::Reached, "PC={:#x}", m.cpu.regs.r[15]);
        assert_eq!(m.cpu.ipsr, 0, "exception trapped, SP={:#x}", m.cpu.sp());
        assert_eq!(m.mem.read32(STATUS), 1, "probe startup or panic");
        assert!((STACK_BOTTOM..=STACK_TOP).contains(&m.cpu.sp()));
        for addr in (STACK_BOTTOM - 64..STACK_BOTTOM).step_by(4) {
            assert_eq!(m.mem.read32(addr), 0xa5a5_a5a5, "stack guard at {addr:#x}");
        }
        check_peripherals(m, self.route, self.i2c2);
        assert!(
            m.sys.strict.errors.borrow().is_empty(),
            "{:?}",
            m.sys.strict.errors
        );
    }
}

// The USART peer works even with an incorrect pin mux. Check the actual GPIO
// registers separately, including the reset state of every non-radio output.
fn check_peripherals(m: &Mcu, route: Route, i2c2: bool) {
    let reg = |addr| m.sys.p.read(&m.sys, addr, 4);
    assert_eq!(m.sys.p.f4.clocks.borrow().current().hclk, 48_000_000);
    let gate = match route {
        Route::Pa9Pa10 => 1 << 17,
        Route::Pb6Pb7 => 1 << 18,
    };
    assert_eq!(
        reg(RCC + 0x14),
        0x14 | gate,
        "AHB: only SRAM, flash and the radio GPIO port"
    );
    assert_eq!(reg(RCC + 0x18), 1 << 14, "APB2: only USART1");
    assert_eq!(
        reg(RCC + 0x1c),
        u32::from(i2c2) << 22,
        "APB1: no timers or unrelated devices"
    );
    if i2c2 {
        let i2c = 0x4000_5800;
        assert_eq!(reg(i2c), 1, "I2C2 enabled without interrupts or DMA");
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
    assert!(m.sys.p.f4.uart_rx.borrow()[1].is_empty());

    let ports = m.sys.p.f4.ports.borrow();
    for index in [0, 1, 2, 3, 5] {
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

#[test]
fn the_peer_can_distinguish_a_trapped_hardfault_from_a_completed_run() {
    // Negative control. Replace the first instruction in this MCU's private
    // flash with UDF. The exception handler spins, so execution can reach
    // the requested cycle without the probe having run at all.
    let mut m = Machine::new(1, Route::Pa9Pa10).mcu;
    m.load(&0xde00_u16.to_le_bytes(), probe().entry & !1);
    let stop = m.run_until(200, &mut |_, _| Ok(None));
    assert_eq!(stop, Stop::Reached);
    assert_eq!(m.cpu.ipsr, 3);
    assert_eq!(m.cpu.regs.r[15] & !1, m.mem.read32(FLASH + 3 * 4) & !1);
    assert_eq!(m.mem.read32(STATUS), 0);
}
