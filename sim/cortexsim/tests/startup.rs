//! Startup invariants common to every packed application. The slot-specific
//! reset instructions and inherited peripheral state are in smoke.rs and handoff.rs.
mod harness;
use cortexsim_core::cpu::Memory;
use harness::{
    image, profile,
    unit::{both, MiioLink, Unit},
};
use purifier_models::Hardware;

/// Independent of the firmware layout. Include the last partial 16-byte read.
fn settings_chunks(board: Hardware) -> u64 {
    match board {
        Hardware::Mb3 => 512,
        Hardware::Meb1 => 23,
        Hardware::Mb5 | Hardware::Vb4 => 16,
        Hardware::Za1 => 48,
    }
}

#[test]
fn application_selects_its_vectors_and_repeats_a_mismatched_read() {
    let board = profile::product(image::model()).board;
    let (entry, runtime) = match board {
        Hardware::Mb3 => (0x0800_c200, 0x0800_c400),
        Hardware::Za1 => (0x0800_2000, 0x0800_2000),
        _ => (0x0800_8000, 0x0800_8000),
    };
    let mut unit = Unit::startup();
    const VTOR: u32 = 0xe000_ed08;
    both!(unit, b => {
        assert_eq!(b.mcu.mem.read32(VTOR),entry,"initial table");
        b.ee.borrow_mut().glitch_on_read = 2;
    });
    unit.run(6000);
    both!(unit, b => {
        assert_eq!(b.mcu.mem.read32(VTOR),runtime,"runtime table");
        // First pass, failure in the comparison pass, then two good passes.
        let reads = u64::from(b.ee.borrow().reads);
        assert!(reads >= 3 * settings_chunks(board) + 2, "only {reads} EEPROM reads");
    });
    assert_eq!(unit.get(91, 1), "1");
    assert_eq!(
        unit.get(91, 3).parse::<u32>().unwrap() & 32,
        0,
        "persistent EEPROM fault"
    );
    assert_eq!(unit.resets(), 0);
}

/// A local start must settle at the calibrated Auto target for 74 µg/m³
/// even if the radio never acknowledges a single line.
#[test]
fn local_auto_without_radio_replies() {
    use harness::unit::{Slot, Transfer};
    let mut u = Unit::startup();
    let expected_hz = match profile::product(image::model()).board {
        Hardware::Mb3 => 432,
        Hardware::Meb1 => 328,
        Hardware::Mb5 => 339,
        Hardware::Vb4 => 295,
        Hardware::Za1 => 383,
    };
    if let Slot(s) = &mut u.board {
        // The standard slot fixture restores power on. Start from a saved off state.
        s.b.ee.borrow_mut().poke(image::POWER_WORD, 0);
    }
    both!(u, b => {
        b.host.silent = true;
        let mut pms = b.pms.borrow_mut();
        pms.header = 0x44;
        pms.pm25 = 74;
    });
    u.run(8000);
    assert_eq!(u.clock(), 0);
    // The 3H toggles power on release after a long touch.
    let hold_ms = if matches!(u.board, Slot(_)) {
        3200
    } else {
        200
    };
    for down in [true, false] {
        match &mut u.board {
            Slot(s) => s.b.set_touch(down),
            Transfer(s) if s.b.touch.is_some() => s.b.set_touch(u8::from(down)),
            Transfer(s) => s.b.set_key(0, down),
        }
        u.run(if down { hold_ms } else { 22_000 });
    }
    assert_eq!(u.clock(), expected_hz);
    u.door(true);
    u.run(125);
    assert_eq!(u.clock(), 0);
    assert!(u.host().sent.is_empty());
    assert_eq!(u.resets(), 0);
}

crate::scenarios! { [meb1] {
    transfer::starts_from_an_inherited_state,
    transfer::supervision_marks_a_boot_healthy_without_a_host,
} }

crate::scenarios! { [mb5, vb4, za1] {
    transfer::starts_from_an_inherited_state,
} }

mod transfer {
    //! Exercise the common pre-init code on each transfer image.
    use crate::harness::unit::{MiioLink, Unit};

    /// A synthetic predecessor leaves a running PLL, SysTick and a pending
    /// timer IRQ. It hands over with interrupts masked. This does not assume
    /// which state the real loader leaves behind.
    pub fn starts_from_an_inherited_state() {
        let board = crate::harness::image::board_id();
        boot(if board == "meb1" {
            Pll::Hsi
        } else {
            Pll::Irc8m
        });
        if board == "mb5" {
            // The 4 uses a crystal at runtime. Exercise both an inherited
            // multiplier it must replace and its own external source.
            boot(Pll::Crystal);
        }
    }

    enum Pll {
        Hsi,
        Irc8m,
        Crystal,
    }

    fn boot(pll: Pll) {
        let mut u = Unit::fresh();
        // Let the oscillator and clock switch settle without executing
        // the application before the synthetic handoff.
        let idle = u.endless_loop();
        let entry = u.transfer().mcu.cpu.regs.r[15];
        u.transfer().mcu.cpu.regs.r[15] = idle;
        u.transfer().mcu.cpu.regs.primask = 1;
        let sys = u.transfer().mcu.sys.clone();
        let write = |a, v| sys.p.write(&sys, a, 4, v);
        let read = |a| sys.p.probe_read(&sys, a, 4);
        let (source, apb1) = match pll {
            Pll::Hsi => {
                // F412, HSI / 16 * 144 / 2. APB1 at half the core clock.
                write(0x4002_3804, 0x2200_2410);
                write(0x4002_3800, 0x0100_0083);
                write(0x4002_3808, 0x1002);
                (0x4002_3808, 0x4002_3840)
            }
            Pll::Crystal => {
                // GD32 on the 4, using the external oscillator / 2 * 9.
                write(0x4002_1000, 0x0001_0083);
                u.run(2);
                write(0x4002_1004, 0x001f_8400);
                write(0x4002_1000, 0x0101_0083);
                u.run(2);
                write(0x4002_1004, 0x001f_8402);
                (0x4002_1004, 0x4002_101c)
            }
            Pll::Irc8m => {
                // GD32, IRC8M / 2 * 18. Smartmi later switches to 120 MHz.
                write(0x4002_1004, 0x0804_0400);
                write(0x4002_1000, 0x0100_0083);
                write(0x4002_1004, 0x0804_0402);
                (0x4002_1004, 0x4002_101c)
            }
        };
        u.run(1);
        u.transfer().mcu.cpu.regs.r[15] = entry;
        assert_eq!(
            read(source) & 0x0c,
            8,
            "precondition: PLL selected {:#x}",
            read(source)
        );
        // Enable the deadline timer and leave its interrupt pending.
        let (timer, irq, clock) = if u.id == "vb4" {
            (0x4000_0400, 29, 1 << 1)
        } else {
            (0x4000_0800, 30, 1 << 2)
        };
        write(apb1, clock | 1 << 18);
        write(timer + 0x0c, 1);
        write(timer, 1);
        write(0xe000_e100, 1 << irq);
        write(0xe000_e200, 1 << irq);
        write(0xe000_e014, 999);
        write(0xe000_e010, 7);
        assert_ne!(read(timer) & 1, 0);
        assert_ne!(read(0xe000_e100) & (1 << irq), 0);
        assert_ne!(read(0xe000_e200) & (1 << irq), 0);
        assert_eq!(read(0xe000_e010) & 7, 7);
        u.run(8000);
        assert_eq!(u.failed_starts(), Some(0));
        u.on();
        assert!(u.clock() > 0, "fan did not start");
        assert_eq!(u.resets(), 0);
    }

    /// The Elite has no automatic fallback to a polling loader. A working
    /// motor supervisor alone qualifies the boot even if the host stays silent.
    pub fn supervision_marks_a_boot_healthy_without_a_host() {
        use cortexsim_core::cpu::Memory;
        let mut u = Unit::with_host(0);
        u.run(61_000);
        assert_eq!(u.resets(), 0);
        let b = u.transfer();
        assert_eq!(b.mcu.mem.read32(0x4000_2870), 0xb07a, "boot signature");
        assert_eq!(b.mcu.mem.read32(0x4000_2874), 0xff, "attempt count");
    }
}
