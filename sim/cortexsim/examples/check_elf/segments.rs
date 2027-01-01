//! Clock register readback from a running Cortex-M0 image. The independent
//! fixtures use 48 MHz HSI/PLL, Standard-mode I²C and 8N1 serial links.
//! The segmented scenarios exercise the packed file and fault-stop paths.
use cortexsim_core::mcu::Stop;
use firmware_scenarios::assembly::{Product, ProductBoard, ProductOptions};
use firmware_scenarios::wiring_reference::{uart_pads, UartMux};
use std::path::Path;

pub fn divisors(id: &str, path: &Path) {
    let product = Product::by_id(id).expect("segment clock fixture");
    let elf = std::fs::read(path).expect("build the segment controller ELF first");
    let mut board = ProductBoard::new(
        product,
        &elf,
        ProductOptions {
            pms_control: true,
            ..Default::default()
        },
    )
    .expect("controller startup");
    board.mcu.sys.strict.on.set(true);
    assert_eq!(board.run_ms(100), Stop::Reached);
    let sys = board.mcu.sys.clone();
    assert!(sys.strict.errors.borrow().is_empty());
    let read = |reg| sys.p.probe_read(&sys, reg, 4);
    assert_eq!(read(0x4002_1004), 0x0028_000a, "RCC CFGR");
    assert_eq!(read(0x4000_1028), 47_999, "1 kHz TIM6");
    assert_eq!(read(0x4000_3004), 0, "IWDG prescaler");
    assert_eq!(read(0x4000_3008), 1_999, "200 ms IWDG");
    assert_eq!(read(0xe000_e014), 959_999, "20 ms SysTick");
    // 4 clocks per tick. The two SCL phases span 59 and 60 ticks,
    // with an additional two kernel clocks per transition.
    const STANDARD: u32 = 0x30e3_3a3b;
    assert_eq!(read(0x4000_5810), STANDARD, "I2C2 TIMINGR");
    let (radio, particles) = match id {
        "mb4" | "mb4a" => (0x4001_380c, 0x4000_440c),
        "rmb1" => {
            assert_ne!(read(0x4002_1030) & 16, 0, "I2C1 must select SYSCLK");
            assert_eq!(read(0x4000_5410), STANDARD, "I2C1 TIMINGR");
            (0x4000_440c, 0x4001_380c)
        }
        _ => panic!("missing segment UART fixture for {id}"),
    };
    assert_eq!(read(radio), 417, "radio BRR");
    assert_eq!(read(particles), 5000, "particle BRR");

    for (role, route) in ["radio", "particles", "controls"]
        .into_iter()
        .zip(uart_pads(id))
    {
        let Some(route) = route else { continue };
        let UartMux::Alternate(expected) = route.mux else {
            panic!("{id} {role} has no F030 mux reference");
        };
        for (direction, (port, pad)) in [("TX", route.wires.tx), ("RX", route.wires.rx)] {
            let base = 0x4800_0000 + 0x400 * u32::from(port);
            let pad = u32::from(pad);
            assert_eq!(
                read(base) >> (2 * pad) & 3,
                2,
                "{id} {role} {direction} MODER"
            );
            let afr = base + 0x20 + 4 * (pad / 8);
            assert_eq!(
                read(afr) >> (4 * (pad % 8)) & 15,
                expected,
                "{id} {role} {direction} AFR"
            );
        }
    }
}
