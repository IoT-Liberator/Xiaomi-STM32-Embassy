//! What ends a run and what comes after it, the same on all five models: a fault, a
//! panic or a hang of the running firmware stops the fan and starts it again in the
//! saved mode. The third one stays stopped until a power cycle. The loaders are not
//! here: a reset starts the application again. `mcu/xtask/src/sim.rs` says which of these
//! scenarios are for some boards only.
//!
//! `fault_stop.rs` has the 3H's stop itself, `four_pro.rs` the failed starts of the 4 Pro,
//! `main_loop_timing.rs` how far the main loop stays from its deadline.

mod harness;

use cortexsim_core::cpu::Memory;
use harness::any_board::{MiioLink, Other, ThreeH, Unit, both};
use harness::spare_ram;

#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    /// The first instruction of the HardFault handler.
    Fault,
    /// The panic handler.
    Panic,
    /// The main loop stops, interrupts go on.
    Hang,
    /// It stops with all interrupts masked: only the watchdog is left.
    MaskedHang,
    /// What drives the motor is 400 ms late, once, and goes on.
    Late,
}
const ENDS: [End; 5] = [End::Fault, End::Panic, End::Hang, End::MaskedHang, End::Late];

impl Unit {
    fn symbol(&mut self, name: &str) -> u32 {
        both!(self, b => b.elf.symbols.iter().find(|s| s.2 == name || s.2.ends_with(name)).unwrap_or_else(|| panic!("no {name}")).0)
    }
    /// Whether the fan stood meanwhile.
    fn end(&mut self, how: End) -> bool {
        let mut stopped = false;
        match how {
            End::Fault => {
                let at = self.symbol("HardFault");
                self.go_to(at);
            }
            End::Panic => {
                // `None.expect("test")`, with the words it wants in unused RAM.
                let at = spare_ram(self.id);
                let panic = both!(self, b => {
                    for (i, w) in [u32::from_le_bytes(*b"test"), 0, at, 4, 1, 1].into_iter().enumerate() {
                        b.mcu.mem.write32(at + 4 * i as u32, w);
                    }
                    let find = |t: &str| b.elf.symbols.iter().find(|s| s.2.contains(t)).map(|s| s.0);
                    find("option13expect_failed").or_else(|| find("option::expect_failed")).or_else(|| find("rust_begin_unwind")).expect("the panic")
                });
                self.go_to(panic);
                both!(self, b => (b.mcu.cpu.regs.r[0], b.mcu.cpu.regs.r[1], b.mcu.cpu.regs.r[2]) = (at, 4, at + 8));
            }
            End::Hang => self.hang(),
            End::Late => {
                // The 3H's supervisor runs in the interrupt of SPI4.
                let level = if self.id == "mb3" { 16 + 84 } else { 0 };
                let at = self.endless_loop();
                let back = self.go_to_from(level, at);
                let resets = self.resets();
                for _ in 0..40 {
                    self.run(10);
                    stopped |= self.clock() == 0;
                }
                if self.resets() == resets {
                    both!(self, b => b.mcu.cpu.regs.r[15] = back);
                }
            }
            End::MaskedHang => {
                self.hang();
                both!(self, b => b.mcu.cpu.regs.primask = 1);
            }
        }
        stopped
    }
}

/// Twice it starts again in its mode, the third time it stays stopped. Only a power
/// cycle ends that.
#[test]
fn starts_again_twice_after_any_stop() {
    std::thread::scope(|scope| {
        for how in ENDS {
            scope.spawn(move || {
                let mut u = Unit::running();
                let id = u.id;
                let clock = u.clock();
                for n in 1..=3 {
                    let mut stopped = u.end(how);
                    // The watchdog has 3 s, and the slow clock is not exact.
                    for _ in 0..450 {
                        u.run(10);
                        stopped |= u.clock() == 0;
                    }
                    assert!(stopped, "{id}, {how:?} {n}: the fan ran on");
                    u.run(12_000);
                    assert_eq!(u.resets(), n, "{id}, {how:?}: resets");
                    let expected = if n < 3 { clock } else { 0 };
                    assert_eq!(u.clock(), expected, "{id}, {how:?}: fan after stop {n}");
                }
                u.run(30_000);
                assert_eq!((u.clock(), u.resets()), (0, 3), "{id}, {how:?}: until a power cycle");
                power_cycle(&mut u);
                u.run(12_000);
                assert_eq!(u.clock(), clock, "{id}, {how:?}: after a power cycle");
            });
        }
    });
}

/// The reset flags of a power-on. RAM and backup registers stay as they were, as if
/// something had kept them alive.
fn power_cycle(u: &mut Unit) {
    const POWER: u32 = 1 << 27 | 1 << 26;
    match &mut u.board {
        ThreeH(s) => {
            let table = s.b.boot_vtor;
            s.b.mcu.system_reset(POWER, Some(table));
        }
        Other(s) => {
            let table = s.b.start;
            s.b.mcu.system_reset(POWER, Some(table));
        }
    }
}

/// Ten good minutes, and the count begins again.
#[test]
fn forgets_the_stops_after_ten_good_minutes() {
    let mut u = Unit::running();
    for n in 1..=4 {
        if n == 3 {
            u.run(605_000);
        }
        u.hang();
        u.run(16_000);
        assert_eq!(u.resets(), n);
        assert!(u.clock() > 0, "{}: stopped after {n}", u.id);
    }
}

/// `91:7` names the cause, the part that ran and the reason, on every model.
#[test]
fn tells_how_the_last_run_ended() {
    let mut u = Unit::fresh();
    u.run(1500);
    assert_eq!(u.get(91, 7), "\"0,0,0\"", "{}: at power-on", u.id);
    // The 3H's motor goes on in its interrupt, so there the watchdog ends a hang.
    let hang = if u.id == "mb3" { (End::Hang, "3", "0") } else { (End::Hang, "1", "3") };
    for healthy in [true, false] {
        for (how, cause, why) in [(End::Fault, "1", "2"), (End::Panic, "1", "1"), hang, (End::MaskedHang, "3", "0"), (End::Late, "1", "3")] {
            let mut u = if healthy { Unit::running() } else { Unit::fresh() };
            if !healthy {
                u.run(1500);
            }
            u.end(how);
            u.run(14_000);
            let last = u.get(91, 7);
            let parts: Vec<&str> = last.trim_matches('"').split(',').collect();
            assert_eq!((parts[0], parts[2]), (cause, why), "{} {how:?}, healthy {healthy}: {last}", u.id);
            assert!(parts[1].parse::<u8>().is_ok_and(|step| (1..=8).contains(&step)), "{last}");
        }
    }
}

/// The page with the loader's mark and the first word of the application.
fn mark(id: &str) -> (u32, u32) {
    match id {
        "mb5" | "vb4" => (0x0800_7800, 0x0800_8000),
        "za1" => (0x0807_F800, 0x0800_2000),
        _ => panic!("{id} has no such mark"),
    }
}

/// What the original firmware of 4, 4 Pro and Smartmi does at an update offer: the fan
/// stops, one page is erased, the mark is written, and a reset gives way to the loader.
#[test]
fn hands_over_to_the_loader() {
    for how in ["request", "request with a word", "failed starts", "no host"] {
        let request = how.starts_with("request");
        let mut u = Unit::with_host(if how == "no host" { 0 } else { 20 });
        let (page, vectors) = mark(u.id);
        let id = u.id;
        let b = u.one_of_four();
        for at in (page - 4..page + 0x800).step_by(4) {
            b.mcu.load(&(0xA500_0000 | at).to_le_bytes(), at);
        }
        let first = b.mcu.mem.read32(vectors);
        let word = |u: &Unit, at: u32| match &u.board {
            Other(s) => s.word(at),
            ThreeH(_) => 0,
        };
        let expected = match how {
            _ if request => {
                u.run(8000);
                let (s, p, v) = u.favorite_run()[0];
                u.change(s, p, v);
                u.run(2000);
                assert!(u.clock() > 0);
                both!(u, b => b.host.queue.push_back(if how == "request" { "down update_fw" } else { "down update_fw auto" }.into()));
                1
            }
            "failed starts" => {
                for _ in 0..3 {
                    u.run(1500);
                    u.end(End::Fault);
                    u.run(10);
                }
                4
            }
            _ => {
                // Three starts of 60 s without an answer.
                u.run(183_000);
                4
            }
        };
        for _ in 0..if request { 250 } else { 500 } {
            if word(&u, page) == 0xFFFF_FF01 && u.resets() == expected {
                break;
            }
            u.run(10);
        }
        assert_eq!((word(&u, page), u.resets()), (0xFFFF_FF01, expected), "{id}, {how}: the mark");
        assert!((1..0x200).all(|i| word(&u, page + 4 * i) == u32::MAX), "{id}: one page erased");
        assert_eq!((word(&u, page - 4), word(&u, vectors)), (0xA500_0000 | (page - 4), first), "{id}: nothing else");
        if request {
            let b = u.one_of_four();
            assert_eq!(b.reset_log[0].1, "SYSRESETREQ");
            assert!(b.fan.borrow().last_stop_us + 40_000 < b.reset_log[0].0 / 1000, "the fan stops first");
        }
        if how == "failed starts" {
            u.run(500);
            assert_eq!(u.failed_starts(), Some(1), "{id}: three new attempts");
        }
    }
}

/// The hand-over to the loader hangs, after two stops that counted: it is not the third.
#[test]
fn a_stop_during_the_hand_over_does_not_count() {
    let mut u = Unit::running();
    // Where the reason is noted: a backup register, or the 3H's reserved RAM.
    let noted = |u: &mut Unit| match &u.board {
        ThreeH(s) => s.read32(0x2003_FFF8) >> 12 & 7,
        Other(s) => s.reg(0x4000_6C20),
    };
    for n in 1..=2 {
        u.hang();
        u.run(16_000);
        assert_eq!(u.resets(), n);
    }
    both!(u, b => b.host.queue.push_back("down update_fw".into()));
    let mut under_way = false;
    for _ in 0..400_000 {
        both!(u, b => {
            let next = b.mcu.ns() + 20_000;
            b.run_until_ns(next);
        });
        if noted(&mut u) == 5 {
            under_way = true;
            break;
        }
    }
    assert!(under_way, "{}: no hand-over", u.id);
    assert_eq!(u.clock(), 0, "the fan stops first");
    let at = u.endless_loop();
    both!(u, b => b.mcu.cpu.regs.r[15] = at);
    u.run(16_000);
    assert_eq!(u.resets(), 3);
    assert!(u.clock() > 0, "{}: the hand-over counted", u.id);
}

/// The 3H's motor fault is cleared at the panel only, so a restart keeps it.
#[test]
fn the_3h_keeps_its_latched_motor_over_a_restart() {
    let mut u = Unit::running();
    both!(u, b => b.fan.borrow_mut().stalled = true);
    u.run(60_000);
    both!(u, b => b.fan.borrow_mut().stalled = false);
    assert_eq!(u.clock(), 0);
    u.hang();
    for _ in 0..200 {
        u.run(100);
        assert_eq!(u.clock(), 0, "the restart cleared the latch");
    }
    assert_eq!(u.resets(), 1);
    power_cycle(&mut u);
    u.run(12_000);
    assert!(u.clock() > 0, "a power cycle clears it");
}

/// A debugger that halts the 3H's core stops the watchdog with it, like the timers of the
/// supervisor.
#[test]
fn the_3h_watchdog_stands_still_with_its_core() {
    let mut u = Unit::running();
    let ThreeH(s) = &mut u.board else { panic!("a scenario of the 3H") };
    const FREEZE: u32 = 0xE004_2008;
    const TIM2_TIM4_IWDG: u32 = 1 | 1 << 2 | 1 << 12;
    let sys = s.b.mcu.sys.clone();
    assert_eq!(sys.p.probe_read(&sys, FREEZE, 4) & TIM2_TIM4_IWDG, TIM2_TIM4_IWDG);
}
