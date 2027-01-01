//! Startup invariants common to every packed application. The slot-specific
//! reset instructions and inherited peripheral state are in smoke.rs and handoff.rs.
mod harness;
#[path = "harness/lockstep.rs"]
mod lockstep;

/// Exercise exactly the ELF that accompanies this product's packed image.
#[test]
fn radio_lockstep_before_and_after_a_power_cut() {
    let id = image::reference_board_id();
    let model = profile::product(image::selected_model()).model_line;
    let elf = firmware_scenarios::elf::Elf::parse(&image::elf(id)).unwrap();
    let ids = profile::expected(id).ids();
    lockstep::exercise(id, model, elf, ids.power, ids.pm25);
}

#[path = "startup/interrupts.rs"]
mod interrupts;
use cortexsim_core::cpu::Memory;
use harness::{
    image, profile,
    unit::{MiioLink, Unit},
};
use purifier_profiles::Hardware;

/// Independent of the firmware layout. Include the last partial 16-byte read.
fn settings_chunks(board: Hardware) -> u64 {
    match board {
        Hardware::AcM6B01 => 512,
        Hardware::Meb1Board => 23,
        Hardware::Mb5Board | Hardware::AcM15ScB01 => 16,
        Hardware::Za1Board => 48,
    }
}

#[test]
fn application_selects_its_vectors_and_repeats_a_mismatched_read() {
    let board = profile::product(image::selected_model()).board;
    let (entry, runtime) = match board {
        Hardware::AcM6B01 => (0x0800_c200, 0x0800_c400),
        Hardware::Za1Board => (0x0800_2000, 0x0800_2000),
        _ => (0x0800_8000, 0x0800_8000),
    };
    let mut unit = Unit::startup();
    const VTOR: u32 = 0xe000_ed08;
    {
        let b = &mut unit.board.b;
        assert_eq!(b.mcu.mem.read32(VTOR), entry, "initial table");
        b.ee.borrow_mut().glitch_on_read = 2;
    };
    unit.run(6000);
    {
        let b = &mut unit.board.b;
        assert_eq!(b.mcu.mem.read32(VTOR), runtime, "runtime table");
        // First pass, failure in the comparison pass, then two good passes.
        let reads = b.ee.borrow().reads;
        assert!(
            reads >= 3 * settings_chunks(board) + 2,
            "only {reads} EEPROM reads"
        );
    };
    assert_eq!(unit.get(91, 1), "1");
    assert_eq!(
        unit.get(91, 3).parse::<u32>().unwrap() & 32,
        0,
        "persistent EEPROM fault"
    );
    assert_eq!(unit.resets(), 0);
}

/// Address NACK until 50 ms after the first failed access, then a healthy EEPROM.
#[test]
fn restores_settings_after_the_eeprom_answers_late() {
    use cortexsim_core::{f4::I2cDevice, system::System};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    struct DelayedEeprom {
        device: Rc<RefCell<dyn I2cDevice>>,
        ready: Rc<Cell<bool>>,
        refused: Rc<Cell<u32>>,
    }
    impl I2cDevice for DelayedEeprom {
        fn start(&mut self, system: &System, read: bool) -> bool {
            if !self.ready.get() {
                self.refused.set(self.refused.get() + 1);
                return false;
            }
            self.device.borrow_mut().start(system, read)
        }

        fn write(&mut self, system: &System, byte: u8) -> bool {
            self.device.borrow_mut().write(system, byte)
        }

        fn read(&mut self, system: &System) -> u8 {
            self.device.borrow_mut().read(system)
        }

        fn stop(&mut self, system: &System) {
            self.device.borrow_mut().stop(system);
        }
    }

    let mut unit = Unit::startup();
    let system = unit.board.b.mcu.sys.clone();
    let ready = Rc::new(Cell::new(false));
    let refused = Rc::new(Cell::new(0));
    {
        let mut buses = system.p.f4.i2c_devs.borrow_mut();
        let (_, eeprom) = buses
            .iter_mut()
            .flatten()
            .find(|(address, _)| *address == 0x50)
            .expect("startup has a settings EEPROM");
        *eeprom = Rc::new(RefCell::new(DelayedEeprom {
            device: eeprom.clone(),
            ready: ready.clone(),
            refused: refused.clone(),
        }));
    }
    for _ in 0..2000 {
        unit.run(1);
        if refused.get() > 0 {
            break;
        }
    }
    assert!(refused.get() > 0, "failed EEPROM address probe");
    unit.run(50);
    ready.set(true);
    unit.run(6000);
    assert_eq!(
        unit.get(91, 3).parse::<u32>().unwrap() & 32,
        0,
        "a late answer must recover without a storage fault"
    );
    assert_eq!(unit.resets(), 0);
}

/// A local start must settle at the calibrated Auto target for 74 µg/m³
/// after more than a minute without any radio reply.
#[test]
fn local_auto_without_radio_replies() {
    let mut u = Unit::startup();
    // Interpolate 19/45 of the 55–100 µg/m³ span. Include timer divider
    // quantization in the expected clock measured at the motor pin.
    let expected_hz = match profile::product(image::selected_model()).board {
        Hardware::AcM6B01 => 399,
        Hardware::Meb1Board => 328,
        Hardware::Mb5Board => 378,
        Hardware::AcM15ScB01 => 321,
        Hardware::Za1Board => 402,
    };
    if u.id == "mb3" {
        let s = &mut u.board;
        // The standard slot fixture restores power on. Start from a saved off state.
        s.b.ee.borrow_mut().poke(image::POWER_WORD, 0);
    }
    {
        let b = &mut u.board.b;
        b.host.silent = true;
        let mut pms = b.pms.borrow_mut();
        pms.header = 0x44;
        pms.pm25 = 74;
    };
    u.run(61_000);
    assert_eq!(u.resets(), 0, "silence triggered a reset");
    assert_eq!(u.failed_starts(), Some(0), "boot did not qualify");
    assert_eq!(u.clock(), 0);
    // The 3H toggles power on release after a long touch.
    let hold_ms = if u.id == "mb3" { 3200 } else { 200 };
    for down in [true, false] {
        if u.board.b.dedicated_touch.is_some() {
            u.board.b.set_dedicated_touch(down);
        } else if u.board.b.touch.is_some() {
            u.board.b.set_touch(u8::from(down));
        } else {
            u.board.b.set_key(0, down);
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

crate::scenarios! { [meb1, mb5, vb4, za1] {
    transfer::starts_from_an_inherited_state,
    interrupts::drops_loader_interrupts_before_unmasking,
    interrupts::restores_preemption_after_an_inherited_priority_mask,
} }

mod transfer {
    //! Exercise the common pre-init code on each transfer image.
    use crate::harness::unit::{MiioLink, Unit};

    /// A synthetic predecessor leaves a running PLL, SysTick and a pending
    /// timer IRQ. It hands over with interrupts masked. This does not assume
    /// which state the real loader leaves behind.
    pub fn starts_from_an_inherited_state() {
        let board = crate::harness::image::reference_board_id();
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
}

#[path = "harness/delayed_radio.rs"]
mod delayed_radio;

/// Cold boot independent instances from the native candidate transfer.
#[test]
fn cold_boot_repeats_uart_and_pin_trace() {
    image::file().expect("native candidate required");
    let boot = || {
        let mut unit = Unit::startup();
        unit.run(5000);
        let model = profile::product(image::selected_model()).model_line;
        let board = &unit.board.b;
        assert_eq!(
            board.host.first("model ").unwrap().1,
            format!("model {model}")
        );
        assert!(board.host.polls >= 5);
        assert!(board.trace.events > 0);
        assert!(board.reset_log.is_empty());
        (board.trace, board.host.lines.clone())
    };
    assert_eq!(boot(), boot(), "fresh candidate boots diverged");
}

#[test]
fn physical_taps_are_applied_once_during_a_delayed_radio_reply() {
    let mut unit = Unit::startup();
    unit.run(5000);
    let ids = unit.ids();
    let (setting, initial, expected) = match unit.id {
        "mb3" => (ids.light, "0", ["1", "2"]),
        // Smartmi powers off on a hold. Its short tap cycles modes while on.
        "za1" => {
            unit.on();
            (ids.mode, "0", ["1", "2"])
        }
        _ => (ids.power, "false", ["true", "false"]),
    };
    let (service, property) = setting;
    assert!(unit.keeps(setting, initial));
    unit.run(300);
    assert_eq!(unit.get(91, 1), "1");
    let mut revision = delayed_radio::generation(&unit.get(91, 30));
    let mut mb3_keys = (unit.id == "mb3").then(|| unit.board.key_counts());
    let request = format!(
        "down get_properties {service} {property} 91 1 91 2 91 3 91 4 91 5 91 10 91 11 91 12 91 13 91 14 91 15"
    );
    for (offset, value) in [0, 17].into_iter().zip(expected) {
        let reply = delayed_radio::SlowReply::start(&mut unit.board.b, &request, false);
        unit.run(offset);
        let key = |board: &mut firmware_scenarios::assembly::ProductBoard, down| {
            if board.touch.is_some() {
                board.set_touch(u8::from(down));
            } else {
                board.set_key(0, down);
            }
        };
        key(&mut unit.board.b, true);
        unit.run(100);
        reply.assert_pending(&unit.board.b);
        key(&mut unit.board.b, false);
        unit.run(100);
        reply.restore(&mut unit.board.b);
        unit.run(1800);
        assert_eq!(unit.get(service, property), value);
        unit.run(300);
        assert_eq!(
            unit.get(service, property),
            value,
            "effect repeated after release"
        );
        if let Some(previous) = mb3_keys.as_mut() {
            let current = unit.board.key_counts();
            assert_eq!(
                harness::peripherals::key_events_between(*previous, current),
                [(1, false)]
            );
            *previous = current;
        } else {
            let next = delayed_radio::generation(&unit.get(91, 30));
            assert_eq!(
                next,
                revision.wrapping_add(1),
                "press applied more or less than once"
            );
            revision = next;
        }
    }
    unit.on();
    let reply = delayed_radio::SlowReply::start(&mut unit.board.b, &request, false);
    assert!(unit.clock() > 0);
    unit.door(true);
    unit.run(20);
    assert_eq!(
        unit.clock(),
        0,
        "contact did not stop the motor within 20 ms"
    );
    reply.assert_pending(&unit.board.b);
    reply.restore(&mut unit.board.b);
    unit.run(300);
    assert_eq!(unit.clock(), 0, "contact stop was lost after the reply");
    assert_eq!(unit.resets(), 0);
}

#[path = "startup/bus_pads.rs"]
mod bus_pads;

#[path = "startup/resource_registers.rs"]
mod resource_registers;
