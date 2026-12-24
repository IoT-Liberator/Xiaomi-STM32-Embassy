//! The 4 Pro beyond `products.rs`: failed starts, faults, the watchdog and the
//! hand-over to the original loader. `cargo xtask sim --board vb4` names two
//! images: SIM_PRODUCT_ELF, and SIM_PRODUCT_LOADER_ELF built with the
//! `stock-loader` feature. The loader itself is not here: its content is not
//! known, and a reset starts the application again.

use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::Stop;
use cortexsim_purifier::board::AfterReset;
use cortexsim_purifier::product::{ProductBoard, ProductOptions, VB4};

/// The record of failed starts: backup data registers 9 and 10.
const RECORD: [u32; 2] = [0x4000_6C24, 0x4000_6C28];
/// Not used by the firmware: room for an endless loop.
const SPARE: u32 = 0x2000_BFF4;
const PAGE: u32 = 0x0800_7800;

struct Sim(ProductBoard);

fn start(var: &str, f: impl FnOnce(&mut ProductOptions)) -> Option<Sim> {
    if std::env::var("SIM_PRODUCT").as_deref() != Ok("vb4") {
        eprintln!("skipped: SIM_PRODUCT is not vb4");
        return None;
    }
    let path = std::env::var(var).unwrap_or_else(|_| panic!("{var} is not set"));
    let elf = std::fs::read(&path).unwrap_or_else(|e| panic!("{var}={path}: {e}"));
    let mut o = ProductOptions { pms_control: true, filter_tag: true, after_reset: AfterReset::Boot, ..Default::default() };
    f(&mut o);
    Some(Sim(ProductBoard::new(&VB4, &elf, o).expect("board")))
}
fn plain() -> Option<Sim> {
    start("SIM_PRODUCT_ELF", |_| {})
}
fn with_loader() -> Option<Sim> {
    start("SIM_PRODUCT_LOADER_ELF", |_| {})
}

fn count(n: u8) -> u32 {
    0xB07A << 16 | u32::from(n) << 8 | u32::from(!n)
}

impl Sim {
    /// Nothing unmapped or unmodelled may be touched.
    #[track_caller]
    fn run(&mut self, ms: u64) {
        assert_eq!(self.0.run_ms(ms), Stop::Reached);
        let e = self.0.mcu.sys.strict.errors.borrow();
        assert!(e.is_empty(), "unmapped/unmodelled: {:?}", &e[..e.len().min(4)]);
    }
    fn word(&self, addr: u32) -> u32 {
        self.0.mcu.mem.read32(addr)
    }
    fn record(&self) -> u32 {
        let sys = &self.0.mcu.sys;
        let [high, low] = RECORD.map(|at| sys.p.probe_read(sys, at, 4));
        high << 16 | low
    }
    /// Put a loader in front that uses all of RAM and then starts the
    /// application. It leaves the reset flags alone.
    fn busy_loader(&mut self) {
        const AT: u32 = 0x0800_0100;
        let entry = self.word(0x0800_8004);
        let code: [u16; 8] = [0x4803, 0x4904, 0x4A04, 0x4B05, 0xC004, 0x4288, 0xD1FC, 0x4718];
        let mut image: Vec<u8> = code.iter().flat_map(|h| h.to_le_bytes()).collect();
        for w in [0x2000_0000, 0x2000_C000, 0xAAAA_AAAA, entry] {
            image.extend(u32::to_le_bytes(w));
        }
        self.0.mcu.load(&image, AT);
        self.0.mcu.load(&(AT | 1).to_le_bytes(), 0x0800_8004);
    }
    fn resets(&self) -> Vec<&'static str> {
        self.0.reset_log.iter().map(|r| r.1).collect()
    }
    fn clock(&self) -> u32 {
        self.0.fan.borrow().clock_hz()
    }
    fn set(&mut self, what: &str) {
        self.0.host.queue.push_back(format!("down set_properties {what}"));
        self.run(500);
    }
    fn fan_on(&mut self) {
        self.set("2 1 true");
        self.run(1500);
        assert!(self.clock() > 100, "fan clock {}", self.clock());
    }
    /// What a fault does: the handler's first instruction.
    fn fault(&mut self) {
        let at = self.0.elf.symbols.iter().find(|s| s.2 == "HardFault").expect("handler").0;
        self.0.mcu.cpu.regs.r[15] = at & !1;
    }
    /// The main loop stops, interrupts go on.
    fn hang(&mut self) {
        self.0.mcu.mem.write32(SPARE, 0xE7FE_E7FE);
        self.0.mcu.cpu.regs.r[15] = SPARE;
    }
}

#[test]
fn vb4_marks_a_good_start() {
    let Some(mut s) = plain() else { return };
    s.run(1500);
    assert_eq!(s.record(), count(1), "not healthy yet");
    s.run(5000);
    assert_eq!(s.record(), count(0));
    s.run(10_000);
    assert!(s.resets().is_empty());
}

#[test]
fn vb4_resets_after_a_fault_before_the_mark() {
    let Some(mut s) = plain() else { return };
    s.run(1500);
    s.fault();
    s.run(100);
    assert_eq!(s.resets(), ["SYSRESETREQ"]);
    assert_eq!(s.record(), count(2));
    // The next start is a good one.
    s.run(8000);
    assert_eq!(s.record(), count(0));
}

/// A fault or a hang of a healthy application: the same mode again, twice.
/// The third one stays stopped.
#[test]
fn vb4_starts_again_after_late_stops_but_not_for_ever() {
    for hang in [false, true] {
        for loader in [false, true] {
            let Some(mut s) = plain() else { return };
            if loader {
                s.busy_loader();
            }
            s.run(8000);
            s.fan_on();
            s.set("2 4 2");
            s.set("9 5 9");
            s.run(2000);
            let clock = s.clock();
            for n in 1..=3 {
                assert_eq!(s.record(), count(0));
                if hang { s.hang() } else { s.fault() }
                s.run(200);
                assert!(s.clock() == 0 || !hang && n < 3, "the fan stops first");
                s.run(12_000);
                assert_eq!(s.resets().len(), n);
                let after = if n < 3 { clock } else { 0 };
                assert_eq!(s.clock(), after, "stop {n}, hang {hang}, loader {loader}");
            }
            s.run(30_000);
            assert_eq!((s.clock(), s.resets().len()), (0, 3), "until a power cycle");
        }
    }
}

/// Ten good minutes, and the count begins again.
#[test]
fn vb4_forgets_late_stops_after_ten_good_minutes() {
    let Some(mut s) = plain() else { return };
    s.run(8000);
    s.fan_on();
    for n in 1..=2 {
        s.hang();
        s.run(12_000);
        assert_eq!(s.resets().len(), n);
    }
    s.run(605_000);
    for n in 3..=4 {
        s.hang();
        s.run(12_000);
        assert_eq!(s.resets().len(), n);
        assert!(s.clock() > 0, "it runs again");
    }
}

#[test]
fn vb4_watchdog_ends_a_hang() {
    // Before the mark: a counted start, and another one.
    let Some(mut s) = plain() else { return };
    s.run(2000);
    s.hang();
    s.run(3500);
    assert_eq!(s.resets(), ["FWDGT"]);
    assert_eq!(s.record(), count(2));
    // Also in the first instructions, while drivers start and while the
    // settings are read.
    for ms in [5, 60, 200, 900] {
        let mut s = plain().unwrap();
        s.run(ms);
        s.hang();
        s.run(3500);
        assert_eq!(s.resets(), ["FWDGT"], "hang at {ms} ms");
        assert_eq!(s.record() >> 8 & 0xFF, 2);
    }
    // After it: the fan stops within the supervisor's time, not only with
    // the watchdog.
    let mut s = plain().unwrap();
    s.run(8000);
    s.fan_on();
    s.hang();
    s.run(200);
    assert_eq!(s.clock(), 0);
    s.run(2000);
    assert_eq!((s.clock(), s.resets().len()), (0, 0));
    s.run(8000);
    assert_eq!(s.resets(), ["FWDGT"]);
    assert_eq!(s.0.host.lines_since("model", 0).len(), 2, "started again");
}

/// No EEPROM and no reader answer, so every transfer of the start fails.
#[test]
fn vb4_starts_with_a_dead_bus() {
    let Some(mut s) = start("SIM_PRODUCT_ELF", |o| o.reader = false) else { return };
    s.0.mcu.sys.p.f4.i2c_devs.borrow_mut().iter_mut().for_each(Vec::clear);
    s.run(12_000);
    assert!(s.resets().is_empty(), "{:?}", s.resets());
    assert_eq!(s.record(), count(0));
}

#[test]
fn vb4_without_the_loader_stops_after_three_failed_starts() {
    let Some(mut s) = plain() else { return };
    for n in 1..=3 {
        s.run(1500);
        assert_eq!(s.record(), count(n));
        // Each start speaks to the host.
        assert!(s.0.host.lines_since("model", 0).len() >= usize::from(n));
        s.fault();
        s.run(10);
    }
    let lines = s.0.host.lines.len();
    s.run(20_000);
    assert_eq!(s.resets().len(), 3);
    assert_eq!(s.0.host.lines.len(), lines, "the stopped unit speaks");
    assert_eq!(s.word(PAGE), 0xFFFF_FFFF, "flash untouched");
}

#[test]
fn vb4_hands_over_to_the_loader_on_request() {
    let Some(mut s) = with_loader() else { return };
    let page: Vec<u32> = (0..0x200).map(|i| 0xA500_0000 | i).collect();
    for (i, w) in page.iter().enumerate() {
        s.0.mcu.load(&w.to_le_bytes(), PAGE + 4 * i as u32);
    }
    let (below, vector) = (s.word(PAGE - 4), s.word(0x0800_8000));
    s.run(8000);
    s.fan_on();
    s.0.host.queue.push_back("down update_fw".into());
    for _ in 0..250 {
        if s.0.reset_log.is_empty() {
            s.run(10);
        }
    }
    assert_eq!(s.resets(), ["SYSRESETREQ"]);
    assert_eq!(s.word(PAGE), 0xFFFF_FF01, "the mark");
    assert!((1..0x200).all(|i| s.word(PAGE + 4 * i) == 0xFFFF_FFFF), "one page erased");
    assert_eq!((s.word(PAGE - 4), s.word(0x0800_8000)), (below, vector), "nothing else");
    // The fan stopped ahead of the reset.
    let reset_us = s.0.reset_log[0].0 / 1000;
    assert!(s.0.fan.borrow().last_stop_us + 40_000 < reset_us, "erase time passed after the stop");
}

#[test]
fn vb4_hands_over_to_the_loader_after_three_failed_starts() {
    let Some(mut s) = with_loader() else { return };
    for _ in 0..3 {
        s.run(1500);
        s.fault();
        s.run(10);
    }
    s.run(500);
    assert_eq!(s.resets().len(), 4);
    assert_eq!(s.word(PAGE), 0xFFFF_FF01);
    assert_eq!(s.record(), count(1), "three new attempts");
}

/// What the loader does with RAM is unknown: the count must not depend on it.
#[test]
fn vb4_counts_failed_starts_behind_a_loader_that_uses_all_ram() {
    let Some(mut s) = with_loader() else { return };
    s.busy_loader();
    for _ in 0..3 {
        s.run(1500);
        s.fault();
        s.run(100);
    }
    s.run(500);
    assert_eq!(s.resets().len(), 4);
    assert_eq!(s.word(PAGE), 0xFFFF_FF01, "handed over");
}

/// 91:7 tells the start after: cause, part of the main loop, why it stopped.
#[test]
fn vb4_tells_how_the_last_start_ended() {
    fn last(s: &mut Sim) -> Vec<u32> {
        let n = s.0.host.results.len();
        s.0.host.queue.push_back("down get_properties 91 7".into());
        s.run(400);
        let r = &s.0.host.results[n].1;
        r.split('"').nth(1).unwrap_or_else(|| panic!("{r}")).split(',').map(|v| v.parse().unwrap()).collect()
    }
    let Some(mut s) = plain() else { return };
    s.run(1500);
    assert_eq!(last(&mut s), [0, 0, 0], "power on");
    let mut s = plain().unwrap();
    s.run(1500);
    s.fault();
    s.run(1500);
    let l = last(&mut s);
    assert!(l[0] == 1 && (1..=8).contains(&l[1]) && l[2] == 2, "{l:?}");
    // Nothing has happened since.
    let mut s = plain().unwrap();
    s.run(1500);
    s.hang();
    s.run(4500);
    assert_eq!(s.resets(), ["FWDGT"]);
    let l = last(&mut s);
    // The motor deadline comes first.
    assert!(l[0] == 3 && (1..=8).contains(&l[1]) && l[2] == 3, "{l:?}");
}

/// PC8, most likely the supply of the Wi-Fi module, stays high from a loader
/// that drives it to the running application.
#[test]
fn vb4_keeps_the_wifi_module_on_through_its_start() {
    let Some(mut s) = plain() else { return };
    let sys = s.0.mcu.sys.clone();
    let w = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
    w(0x4002_1018, 1 << 4);
    w(0x4001_1010, 1 << 8);
    w(0x4001_1004, 0x4444_4443);
    assert!(sys.p.f4.level(2, 8));
    for us in (0..300_000).step_by(20) {
        s.0.run_until_ns(us * 1000);
        assert!(sys.p.f4.level(2, 8), "low at {us} us");
    }
}

#[test]
fn vb4_with_the_loader_needs_a_host_to_be_healthy() {
    let Some(mut s) = start("SIM_PRODUCT_LOADER_ELF", |o| o.host_step_ms = 0) else { return };
    s.run(59_000);
    assert_eq!(s.record(), count(1));
    assert!(s.resets().is_empty());
    s.run(2500);
    assert_eq!(s.resets(), ["SYSRESETREQ"]);
}

/// Left behind by whatever ran before: a running SysTick, an enabled
/// interrupt that is pending, a timer and the clock on its PLL.
#[test]
fn vb4_starts_from_an_inherited_state() {
    let Some(mut s) = plain() else { return };
    let sys = s.0.mcu.sys.clone();
    let w = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
    w(0x4002_1004, 0x0804_0400); // 72 MHz, APB1 at half of it
    w(0x4002_1000, 0x0100_0083); // IRC8M and the PLL on
    w(0x4002_101C, 1 << 1 | 1 << 18); // TIMER2 and USART2
    w(0x4000_040C, 1);
    w(0x4000_0400, 1);
    w(0xE000_E100, 1 << 29);
    w(0xE000_E200, 1 << 29);
    w(0xE000_E014, 999);
    w(0xE000_E010, 7);
    s.run(8000);
    assert_eq!(s.record(), count(0));
    assert!(s.resets().is_empty(), "{:?}", s.resets());
    s.fan_on();
}

#[test]
fn vb4_tones() {
    let Some(mut s) = plain() else { return };
    /// The notes heard since `from` (ps): whole Hz and ms.
    fn heard(s: &Sim, from: u64) -> Vec<(u32, u32)> {
        let b = s.0.buzzer.borrow();
        let end = s.0.now_ps();
        // The same note again is only the simulator's bookkeeping.
        let mut out: Vec<(u32, u64)> = Vec::new();
        for (i, (t, w)) in b.history.iter().enumerate().filter(|(_, h)| h.0 >= from) {
            let until = b.history.get(i + 1).map_or(end, |n| n.0);
            let hz = if (0.01..0.99).contains(&w.duty()) { w.freq_hz().round() as u32 } else { 0 };
            match out.last_mut() {
                Some(n) if n.0 == hz => n.1 += until - t,
                _ => out.push((hz, until - t)),
            }
        }
        // The registers of a new note are written one after the other.
        out.retain(|n| n.1 > 1_000_000_000);
        // Up to the last sound.
        while out.last().is_some_and(|n| n.0 == 0) {
            out.pop();
        }
        out.iter().map(|n| (n.0, (n.1 as f64 / 1e9).round() as u32)).collect()
    }
    #[track_caller]
    fn expect(s: &mut Sim, what: &str, notes: &[(u32, u32)]) {
        let from = s.0.now_ps();
        if !what.is_empty() {
            s.0.host.queue.push_back(format!("down set_properties {what}"));
        }
        s.run(2000);
        let got = heard(s, from);
        assert_eq!(got.len(), notes.len(), "{what}: {got:?}");
        for (g, n) in got.iter().zip(notes) {
            assert!(g.0.abs_diff(n.0) <= n.0 / 200 && g.1.abs_diff(n.1) <= 2, "{what}: {got:?}");
        }
    }
    let down = [(1568, 122), (1760, 122), (1976, 122)];
    s.run(3000);
    assert_eq!(heard(&s, 0).iter().filter(|n| n.0 > 0).count(), 3, "started switched off");
    expect(&mut s, "2 1 true", &[(1318, 153), (1568, 153), (2093, 153), (1976, 153), (0, 153), (1568, 153)]);
    expect(&mut s, "2 4 1", &[(1760, 122)]);
    expect(&mut s, "2 4 1", &[]);
    let lock = [(1976, 61), (0, 61), (1976, 61), (0, 61), (1976, 61)];
    expect(&mut s, "8 1 true", &lock);
    expect(&mut s, "2 1 false", &down);
    s.0.set_guard(true);
    expect(&mut s, "", &down);
    s.0.set_guard(false);
    expect(&mut s, "", &[(1318, 122), (1046, 122)]);
    // Muted, all but the lock.
    expect(&mut s, "6 1 false", &[]);
    expect(&mut s, "2 1 true", &[]);
    expect(&mut s, "8 1 false", &lock);
    // A fault is silent too.
    s.set("6 1 true");
    s.0.host.queue.push_back("down set_properties 2 1 false".into());
    let mut waited = 0;
    while !s.0.buzzer.borrow().toggling() {
        assert!(waited < 500, "no tone");
        s.run(10);
        waited += 10;
    }
    s.fault();
    s.run(5);
    assert!(!s.0.buzzer.borrow().toggling());
}
