//! What ends a run and what comes after it, the same on all five models: a fault, a
//! panic or a hang of the running firmware stops the fan and starts it again in the
//! saved mode. The third one stays stopped until a power cycle. The loaders are not
//! here: a reset starts the application again.
//!
//! `fault.rs` has the 3H's stop itself, `pro.rs` the failed starts of the 4 Pro.

mod common;
mod image;

use Board::{Other, ThreeH};
use common::Sim;
use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::Stop;
use cortexsim_purifier::board::AfterReset;
use cortexsim_purifier::product::{Product, ProductBoard, ProductOptions};

enum Board {
    ThreeH(Box<Sim>),
    Other(Box<ProductBoard>),
}

/// The same on both kinds of simulated board.
macro_rules! both {
    ($unit:expr, $b:ident => $e:expr) => {
        match &mut $unit.board {
            ThreeH(s) => {
                let $b = &mut s.b;
                $e
            }
            Other($b) => $e,
        }
    };
}

struct Unit {
    id: String,
    board: Board,
}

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
}
const ENDS: [End; 4] = [End::Fault, End::Panic, End::Hang, End::MaskedHang];

/// Power, the favorite mode and its level.
type Ids = [(u32, u32, &'static str); 3];

impl Unit {
    fn new() -> Option<Self> {
        let id = std::env::var("SIM_BOARD").ok()?;
        let board = if id == "mb3" {
            ThreeH(Box::new(common::prepare_with(|o| (o.filter_tag, o.after_reset) = (true, AfterReset::Boot))?))
        } else {
            let o = ProductOptions {
                pms_control: true,
                filter_tag: true,
                after_reset: AfterReset::Boot,
                ..Default::default()
            };
            Other(Box::new(image::board(Product::by_id(&id).unwrap(), o)?))
        };
        let mut u = Unit { id, board };
        u.run(8000);
        for (s, p, v) in u.ids() {
            u.set(s, p, v);
        }
        u.run(4000);
        assert!(u.clock() > 0, "{}: the fan does not run", u.id);
        Some(u)
    }
    fn ids(&self) -> Ids {
        match self.id.as_str() {
            "mb3" => [(2, 2, "true"), (2, 5, "2"), (10, 10, "9")],
            "za1" => [(2, 1, "true"), (2, 5, "2"), (10, 10, "9")],
            "meb1" => [(2, 1, "true"), (2, 4, "2"), (14, 1, "9")],
            _ => [(2, 1, "true"), (2, 4, "2"), (9, 5, "9")],
        }
    }
    fn run(&mut self, ms: u64) {
        match &mut self.board {
            ThreeH(s) => s.run_ms(ms),
            Other(b) => {
                assert_eq!(b.run_ms(ms), Stop::Reached);
                let e = b.mcu.sys.strict.errors.borrow();
                assert!(e.is_empty(), "unmapped/unmodelled: {:?}", &e[..e.len().min(4)]);
            }
        }
    }
    fn ask(&mut self, line: &str) -> Option<String> {
        let from = both!(self, b => {
            b.host.queue.push_back(line.into());
            b.host.results.len()
        });
        for _ in 0..200 {
            self.run(20);
            if let Some(r) = both!(self, b => b.host.results.get(from).map(|r| r.1.clone())) {
                return Some(r);
            }
        }
        None
    }
    fn set(&mut self, s: u32, p: u32, v: &str) {
        let r = self.ask(&format!("down set_properties {s} {p} {v}")).expect("no answer");
        assert_eq!(r.trim_end(), format!("result {s} {p} 0"));
    }
    fn get(&mut self, s: u32, p: u32) -> String {
        let r = self.ask(&format!("down get_properties {s} {p}")).expect("no answer");
        r.strip_prefix(&format!("result {s} {p} 0 ")).unwrap_or(&r).trim_end().to_string()
    }
    fn clock(&mut self) -> u32 {
        both!(self, b => b.fan.borrow().clock_hz())
    }
    fn resets(&mut self) -> usize {
        both!(self, b => b.reset_log.len())
    }
    /// Go on elsewhere, as the main program: an interrupt under way comes to its end
    /// first.
    fn go_to(&mut self, address: u32) {
        both!(self, b => {
            for _ in 0..100_000 {
                if b.mcu.cpu.ipsr & 0x1FF == 0 && b.mcu.cpu.regs.primask == 0 && b.mcu.cpu.regs.basepri == 0 {
                    break;
                }
                let next = b.mcu.ns() + 500;
                b.run_until_ns(next);
            }
            b.mcu.cpu.regs.r[15] = address & !1;
            b.mcu.cpu.sleeping = false;
            b.mcu.sys.cpu_sleeping.set(false);
        });
    }
    fn symbol(&mut self, name: &str) -> u32 {
        both!(self, b => b.elf.symbols.iter().find(|s| s.2 == name || s.2.ends_with(name)).unwrap_or_else(|| panic!("no {name}")).0)
    }
    /// An endless loop in RAM that nothing uses.
    fn hang(&mut self) {
        let at = if matches!(self.id.as_str(), "mb3" | "meb1") { 0x2001_0000 } else { 0x2000_4000 };
        both!(self, b => b.mcu.mem.write32(at, 0xE7FE_E7FE));
        self.go_to(at);
    }
    fn end(&mut self, how: End) {
        match how {
            End::Fault => {
                let at = self.symbol("HardFault");
                self.go_to(at);
            }
            End::Panic => {
                // `None.expect("test")`, with the words it wants in unused RAM.
                let at = if matches!(self.id.as_str(), "mb3" | "meb1") { 0x2001_0000 } else { 0x2000_4000 };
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
            End::MaskedHang => {
                self.hang();
                both!(self, b => b.mcu.cpu.regs.primask = 1);
            }
        }
    }
}

/// Twice it starts again in its mode, the third time it stays stopped. Only a power
/// cycle ends that.
#[test]
fn starts_again_twice_after_any_stop() {
    std::thread::scope(|scope| {
        for how in ENDS {
            scope.spawn(move || {
                let Some(mut u) = Unit::new() else { return };
                let id = u.id.clone();
                let clock = u.clock();
                for n in 1..=3 {
                    u.end(how);
                    // The watchdog has 3 s, and the slow clock is not exact.
                    let mut stopped = false;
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
        Other(b) => {
            let table = b.start;
            b.mcu.system_reset(POWER, Some(table));
        }
    }
}

/// Ten good minutes, and the count begins again.
#[test]
fn forgets_the_stops_after_ten_good_minutes() {
    let Some(mut u) = Unit::new() else { return };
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
    for (how, cause, why) in [(End::Fault, "1", "2"), (End::Panic, "1", "1"), (End::MaskedHang, "3", "0")] {
        let Some(mut u) = Unit::new() else { return };
        u.end(how);
        u.run(14_000);
        let last = u.get(91, 7);
        let parts: Vec<&str> = last.trim_matches('"').split(',').collect();
        assert_eq!((parts[0], parts[2]), (cause, why), "{} {how:?}: {last}", u.id);
        assert!(parts[1].parse::<u8>().is_ok_and(|step| (1..=8).contains(&step)), "{last}");
    }
}

/// The hand-over to the loader hangs, after two stops that counted: it is not the third.
#[test]
fn a_stop_during_the_hand_over_does_not_count() {
    let Some(mut u) = Unit::new() else { return };
    // Where the reason is noted: a backup register, or the 3H's reserved RAM.
    let noted = |u: &mut Unit| match &u.board {
        ThreeH(s) => s.b.mcu.mem.read32(0x2003_FFF8) >> 12 & 7,
        Other(b) => b.mcu.sys.p.probe_read(&b.mcu.sys, 0x4000_6C20, 4),
    };
    if !matches!(u.id.as_str(), "mb3" | "vb4") {
        return;
    }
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
    let at = if u.id == "mb3" { 0x2001_0000 } else { 0x2000_4000 };
    both!(u, b => b.mcu.mem.write32(at, 0xE7FE_E7FE));
    both!(u, b => b.mcu.cpu.regs.r[15] = at);
    u.run(16_000);
    assert_eq!(u.resets(), 3);
    assert!(u.clock() > 0, "{}: the hand-over counted", u.id);
}

/// The 3H's motor fault is cleared at the panel only, so a restart keeps it.
#[test]
fn the_3h_keeps_its_latched_motor_over_a_restart() {
    let Some(mut u) = Unit::new() else { return };
    if u.id != "mb3" {
        return;
    }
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
    let Some(mut u) = Unit::new() else { return };
    let ThreeH(s) = &mut u.board else { return };
    const FREEZE: u32 = 0xE004_2008;
    const TIM2_TIM4_IWDG: u32 = 1 | 1 << 2 | 1 << 12;
    let sys = s.b.mcu.sys.clone();
    assert_eq!(sys.p.probe_read(&sys, FREEZE, 4) & TIM2_TIM4_IWDG, TIM2_TIM4_IWDG);
}

/// The main loop is late for the motor: the fan stops well before the watchdog acts.
/// The 3H drives its motor from an interrupt, which goes on.
#[test]
fn a_hang_stops_the_fan_within_200_ms() {
    let Some(mut u) = Unit::new() else { return };
    if u.id == "mb3" {
        return;
    }
    u.hang();
    u.run(200);
    assert_eq!((u.clock(), u.resets()), (0, 0), "{}", u.id);
}
