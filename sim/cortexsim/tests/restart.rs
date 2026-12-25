//! What ends a run and what comes after it, the same on all five models: a fault, a
//! panic or a hang of the running firmware stops the fan and starts it again in the
//! saved mode. The third one stays stopped until a power cycle. The loaders are not
//! here: a reset starts the application again. `mcu/xtask/src/sim.rs` says which of these
//! scenarios are for some boards only.
//!
//! `fault_stop.rs` has the 3H's stop itself, `four_pro.rs` the failed starts of the 4 Pro.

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
    /// Where the program was before `go_to`.
    left_at: u32,
    /// The fan stood while `end` ran.
    stopped: bool,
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
    /// What drives the motor is 400 ms late, once, and goes on.
    Late,
}
const ENDS: [End; 5] = [End::Fault, End::Panic, End::Hang, End::MaskedHang, End::Late];

/// Power, the favorite mode and its level.
type Ids = [(u32, u32, &'static str); 3];

impl Unit {
    /// Running in a favorite level.
    fn new() -> Self {
        let mut u = Self::fresh();
        u.run(8000);
        for (s, p, v) in u.ids() {
            u.set(s, p, v);
        }
        u.run(4000);
        assert!(u.clock() > 0, "{}: the fan does not run", u.id);
        u
    }
    /// At power-on.
    fn fresh() -> Self {
        Self::with_host(20)
    }
    /// With a host that answers every so many ms, 0: never.
    fn with_host(host_step_ms: u64) -> Self {
        let id = std::env::var("SIM_BOARD").expect("SIM_BOARD is not set");
        let board = if id == "mb3" {
            ThreeH(Box::new(common::prepare_with(|o| (o.filter_tag, o.after_reset, o.host_step_ms) = (true, AfterReset::Boot, host_step_ms))))
        } else {
            let o = ProductOptions {
                pms_control: true,
                host_step_ms,
                filter_tag: true,
                after_reset: AfterReset::Boot,
                ..Default::default()
            };
            Other(Box::new(image::board(Product::by_id(&id).unwrap(), o)))
        };
        Unit { id, board, left_at: 0, stopped: false }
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
    /// Failed starts so far, with a check. A healthy one leaves 0.
    fn failed_starts(&mut self) -> Option<u32> {
        let id = self.id.clone();
        let word = both!(self, b => {
            let read = |at| b.mcu.sys.p.probe_read(&b.mcu.sys, at, 4);
            match id.as_str() {
                "mb3" => b.mcu.mem.read32(0x2003_FFF0),
                // Backup registers 8 and 9 of the F4 count from 0, 9 and 10 of the GD32 from 1.
                "meb1" => read(0x4000_2870) << 16 | read(0x4000_2874),
                _ => read(0x4000_6C24) << 16 | read(0x4000_6C28),
            }
        });
        let count = word >> 8 & 0xFF;
        (word >> 16 == 0xB07A && word & 0xFF == !count & 0xFF).then_some(count)
    }
    /// Go on elsewhere, as the main program: an interrupt under way comes to its end
    /// first, and so do instructions under a condition (IT), which would skip the first
    /// ones there.
    fn go_to(&mut self, address: u32) {
        self.go_to_from(0, address);
    }
    /// The same at the level of an exception.
    fn go_to_from(&mut self, level: u32, address: u32) {
        both!(self, b => {
            for _ in 0..100_000 {
                if b.mcu.cpu.ipsr & 0x1FF == level && b.mcu.cpu.regs.primask == 0 && b.mcu.cpu.regs.basepri == 0 && b.mcu.cpu.it_n == 0 {
                    break;
                }
                let next = b.mcu.ns() + 500;
                b.run_until_ns(next);
            }
            self.left_at = b.mcu.cpu.regs.r[15];
            b.mcu.cpu.regs.r[15] = address & !1;
            b.mcu.cpu.sleeping = false;
            b.mcu.sys.cpu_sleeping.set(false);
        });
    }
    fn symbol(&mut self, name: &str) -> u32 {
        both!(self, b => b.elf.symbols.iter().find(|s| s.2 == name || s.2.ends_with(name)).unwrap_or_else(|| panic!("no {name}")).0)
    }
    /// RAM that nothing uses.
    fn spare(&self) -> u32 {
        if matches!(self.id.as_str(), "mb3" | "meb1") { 0x2001_0000 } else { 0x2000_4000 }
    }
    /// An endless loop there.
    fn hang(&mut self) {
        let at = self.spare();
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
            End::Late => {
                // The 3H's supervisor runs in the interrupt of SPI4.
                let (level, at) = if self.id == "mb3" { (16 + 84, 0x2001_0000) } else { (0, self.spare()) };
                both!(self, b => b.mcu.mem.write32(at, 0xE7FE_E7FE));
                self.go_to_from(level, at);
                let back = self.left_at;
                let resets = self.resets();
                for _ in 0..40 {
                    self.run(10);
                    self.stopped |= self.clock() == 0;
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
    }
}

/// Twice it starts again in its mode, the third time it stays stopped. Only a power
/// cycle ends that.
#[test]
fn starts_again_twice_after_any_stop() {
    std::thread::scope(|scope| {
        for how in ENDS {
            scope.spawn(move || {
                let mut u = Unit::new();
                let id = u.id.clone();
                let clock = u.clock();
                for n in 1..=3 {
                    u.end(how);
                    // The watchdog has 3 s, and the slow clock is not exact.
                    let mut stopped = std::mem::take(&mut u.stopped);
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
    let mut u = Unit::new();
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
            let mut u = if healthy { Unit::new() } else { Unit::fresh() };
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
        let (page, vectors) = mark(&u.id);
        let id = u.id.clone();
        let Other(b) = &mut u.board else { unreachable!() };
        for at in (page - 4..page + 0x800).step_by(4) {
            b.mcu.load(&(0xA500_0000 | at).to_le_bytes(), at);
        }
        let first = b.mcu.mem.read32(vectors);
        let word = |u: &Unit, at: u32| match &u.board {
            Other(b) => b.mcu.mem.read32(at),
            ThreeH(_) => 0,
        };
        let expected = match how {
            _ if request => {
                u.run(8000);
                let (s, p, v) = u.ids()[0];
                u.set(s, p, v);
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
            let Other(b) = &u.board else { unreachable!() };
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
    let mut u = Unit::new();
    // Where the reason is noted: a backup register, or the 3H's reserved RAM.
    let noted = |u: &mut Unit| match &u.board {
        ThreeH(s) => s.b.mcu.mem.read32(0x2003_FFF8) >> 12 & 7,
        Other(b) => b.mcu.sys.p.probe_read(&b.mcu.sys, 0x4000_6C20, 4),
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
    let mut u = Unit::new();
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
    let mut u = Unit::new();
    let ThreeH(s) = &mut u.board else { panic!("a scenario of the 3H") };
    const FREEZE: u32 = 0xE004_2008;
    const TIM2_TIM4_IWDG: u32 = 1 | 1 << 2 | 1 << 12;
    let sys = s.b.mcu.sys.clone();
    assert_eq!(sys.p.probe_read(&sys, FREEZE, 4) & TIM2_TIM4_IWDG, TIM2_TIM4_IWDG);
}

/// The main loop is late for the motor: that ends the run well before the watchdog acts.
/// The 3H drives its motor from an interrupt, which goes on.
#[test]
fn a_hang_stops_the_fan_within_200_ms() {
    let mut u = Unit::new();
    u.hang();
    u.run(140);
    assert!(u.clock() > 0 && u.resets() == 0, "{}: too early", u.id);
    u.run(30);
    assert_eq!((u.clock(), u.resets()), (0, 1), "{}", u.id);
}

/// How long the main loop of the four takes for a pass and for its longest step, which
/// has to end before the motor's deadline of 150 ms. Also with parts that do not answer
/// and a host that never stops writing.
#[test]
fn no_step_comes_near_the_deadline() {
    let mut longest = (0.0, 0.0);
    for what in ["start", "running", "busy host", "doors", "no storage, tag or climate sensor", "no tag"] {
        let results = std::thread::scope(|scope| {
            // Pass: the main loop notes its first step. Step: the deadline's count restarts.
            [false, true].map(|steps| scope.spawn(move || gaps(what, steps))).map(|t| t.join().unwrap())
        });
        let [pass, step] = results;
        eprintln!("{what}: pass {pass:.0} ms, step {step:.0} ms");
        longest = (pass.max(longest.0), step.max(longest.1));
    }
    assert!(longest.1 < 100.0, "a step of {:.0} ms", longest.1);
}

/// The longest time in ms between two writes.
fn gaps(what: &str, steps: bool) -> f64 {
    let mut u = Unit::fresh();
    let at = match (steps, u.id.as_str()) {
        (true, "vb4") => 0x4000_0424,
        (true, _) => 0x4000_0824,
        (false, "meb1") => 0x4000_2868,
        (false, _) => 0x4000_6C1C,
    };
    let Other(b) = &mut u.board else { panic!("not for the 3H") };
    if what.starts_with("no storage") {
        b.mcu.sys.p.f4.i2c_devs.borrow_mut().iter_mut().for_each(Vec::clear);
    }
    if what == "no tag" {
        b.rfid.as_ref().unwrap().borrow_mut().tag = None;
    }
    let from_start = what == "start" || what.starts_with("no ");
    if !from_start {
        u.run(8000);
    }
    let Other(b) = &mut u.board else { panic!("not for the 3H") };
    b.mcu.sys.watch_writes(Some((at, at + 4)));
    let mut log = vec![];
    let (s, p, v) = u.ids()[0];
    for n in 0..120 {
        let Other(b) = &mut u.board else { panic!("not for the 3H") };
        match what {
            "busy host" => {
                b.host.queue.push_back(format!("down set_properties {}", ["5 1 true", "6 1 true", "8 1 false", "2 4 2"][n % 4]));
                b.host.queue.push_back("down get_properties 2 1 2 2 3 1 3 4 3 6 3 7 3 8 4 1 4 3 91 1 91 3 91 5".into());
            }
            "doors" => b.set_guard(n % 8 < 3),
            _ => {}
        }
        if n % 10 == 5 {
            b.host.queue.push_back(format!("down set_properties {s} {p} {v}"));
        }
        u.run(100);
        let Other(b) = &mut u.board else { panic!("not for the 3H") };
        log.extend(b.mcu.sys.take_watched_writes());
    }
    assert_eq!(u.resets(), 0, "{} {what}: a reset", u.id);
    let Other(b) = &mut u.board else { panic!("not for the 3H") };
    let clocks = b.mcu.sys.p.f4.clocks.borrow();
    let times: Vec<f64> = log.iter().filter(|w| w.1 == at && (steps || w.2 & 0xFF == 1)).map(|w| clocks.ns(w.0) as f64 / 1e6).collect();
    assert!(times.len() > 100, "{what}: only {} writes", times.len());
    times.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max)
}

/// A sensor bus that is blocked from before the start does not make the start a failed
/// one: the healthy mark comes in its usual time, also when a device never lets go. The
/// main loop stays far from its deadline of 150 ms.
#[test]
fn a_blocked_bus_does_not_fail_the_start() {
    std::thread::scope(|scope| {
        // The usual start first. SDA held for some clocks, for good, and a controller that
        // is stuck while the program starts. The last one is blocked for good while the unit
        // runs, with a setting to write.
        let runs = [("free", 0), ("some clocks", 7), ("for good", u32::MAX), ("stuck", 1), ("while it runs", 0)].map(|(name, clocks)| {
            scope.spawn(move || {
                let mut u = Unit::fresh();
                let buses: &[usize] = match u.id.as_str() {
                    "mb3" | "meb1" => &[1, 3],
                    "mb5" => &[1],
                    "vb4" => &[2],
                    _ => &[1, 2],
                };
                if name != "stuck" {
                    both!(u, b => for bus in buses {
                        b.mcu.sys.p.f4.i2c_hold(&b.mcu.sys, *bus, clocks);
                    });
                } else {
                    u.run(300);
                    both!(u, b => for bus in buses {
                        b.mcu.sys.p.f4.i2c_stick(*bus);
                    });
                }
                let (mut marked, mut busy) = (None, 0);
                let mut since = None;
                for step in 0..75_000 {
                    if name == "while it runs" && step == 25_000 {
                        for (s, p, v) in u.ids() {
                            u.set(s, p, v);
                        }
                        both!(u, b => for bus in buses {
                            b.mcu.sys.p.f4.i2c_hold(&b.mcu.sys, *bus, u32::MAX);
                        });
                        let (s, p, _) = u.ids()[1];
                        u.set(s, p, "1");
                    }
                    both!(u, b => {
                        let now = b.mcu.ns();
                        b.run_until_ns(now + 200_000);
                        // How long the program goes without a rest once it is up.
                        if b.mcu.cpu.sleeping {
                            since = None;
                        } else if marked.is_some() {
                            busy = busy.max(now - *since.get_or_insert(now));
                        }
                    });
                    if marked.is_none() && u.failed_starts() == Some(0) {
                        marked = Some(both!(u, b => b.mcu.ns()) / 1_000_000);
                    }
                }
                assert_eq!(u.resets(), 0, "{name}: a restart");
                assert_eq!(u.get(91, 1), "1", "{name}: no answer");
                (name, marked, busy / 1000)
            })
        });
        let results = runs.map(|run| run.join().unwrap());
        let usual = results[0].1.expect("free: no healthy mark");
        println!("start: {results:?} (healthy mark in ms, longest work without a rest in us)");
        for (name, marked, busy) in results {
            let marked = marked.unwrap_or_else(|| panic!("{name}: no healthy mark"));
            assert!(marked <= usual + 1000, "{name}: marked after {marked} ms, usually {usual}");
            assert!(busy < 75_000, "{name}: {busy} us without a rest");
        }
    });
}
