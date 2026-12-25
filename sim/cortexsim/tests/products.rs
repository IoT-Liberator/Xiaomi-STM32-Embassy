//! The Elite, 4, 4 Pro and Smartmi: the product scenarios on the packed file of
//! the board, plus tach feedback, a sensor on its own schedule, and a reader
//! that is missing or has a tag.
//!
//! `cargo xtask sim --board meb1` names the board and its image: SIM_BOARD,
//! SIM_FILE, SIM_ELF and SIM_VERSION. The tests of the other boards then stay
//! out of the run.

mod image;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::Stop;
use cortexsim_core::f4::I2cDevice;
use cortexsim_core::system::System;
use cortexsim_purifier::devices::ssd1327::read_png_gray8;
use cortexsim_purifier::board::AfterReset;
use cortexsim_purifier::devices::{Clrc663, Password};
use cortexsim_purifier::miio::tokens;
use cortexsim_purifier::product::{Display, Product, ProductBoard, ProductOptions};

struct Sim {
    b: ProductBoard,
    id: &'static str,
    /// Virtual ms the host has run, as MiioHost.py counts them.
    now: u64,
}

/// "Start Product": the EEPROM blank, with the marker on the 4 and 4 Pro;
/// the particle sensor sends only what the scenario injects.
fn start(id: &str) -> Option<Sim> {
    start_with(id, |o| o.pms_period_ms = 0)
}

fn start_with(id: &str, f: impl FnOnce(&mut ProductOptions)) -> Option<Sim> {
    let p = Product::by_id(id).unwrap();
    // The sensor sleeps until the firmware raises its line, as on a unit.
    let mut o = ProductOptions { pms_control: true, ..Default::default() };
    f(&mut o);
    Some(Sim { b: image::board(p, o)?, id: p.id, now: 0 })
}

impl Sim {
    /// "Host Run". The run must not stop early or touch anything unmapped
    /// or unmodelled.
    fn run(&mut self, ms: u64) {
        let st = self.b.run_ms(ms);
        let pc = self.b.mcu.cpu.regs.r[15] & !1;
        assert_eq!(st, Stop::Reached, "{} stopped at {}", self.id, self.b.describe(pc));
        let e = self.b.mcu.sys.strict.errors.borrow();
        assert!(e.is_empty(), "unmapped/unmodelled: {:?}", &e[..e.len().min(4)]);
        self.now += ms;
    }
    fn four(&self) -> bool {
        matches!(self.id, "mb5" | "mb5a" | "vb4")
    }
    fn wait_line(&mut self, prefix: &str, limit: u64) {
        let mut waited = 0;
        while self.b.host.lines_since(prefix, 0).is_empty() {
            assert!(waited < limit, "no {prefix:?} line within {limit} ms: {:?}", self.b.host.lines);
            self.run(20);
            waited += 20;
        }
    }
    fn wait_event(&mut self, siid: u32, eiid: u32, limit: u64) {
        let mut waited = 0;
        while self.b.host.events_since(siid, eiid, 0).is_empty() {
            assert!(waited < limit, "event {siid} {eiid} missing within {limit} ms");
            self.run(20);
            waited += 20;
        }
    }
    fn ask(&mut self, line: &str) -> String {
        let n = self.b.host.results.len();
        self.b.host.queue.push_back(line.into());
        for _ in 0..100 {
            self.run(20);
            if let Some(r) = self.b.host.results.get(n) {
                return r.1.clone();
            }
        }
        panic!("no result for {line:?} within 2000 ms; last lines {:?}", self.b.host.lines.iter().rev().take(8).collect::<Vec<_>>());
    }
    /// The value as text, or the code if it is not 0.
    fn get(&mut self, siid: u32, piid: u32) -> String {
        let r = self.ask(&format!("down get_properties {siid} {piid}"));
        let t = tokens(&r.split(' ').skip(1).collect::<Vec<_>>());
        if t[2] == "0" { t[3].clone() } else { t[2].clone() }
    }
    fn set(&mut self, siid: u32, piid: u32, value: &str) {
        self.ask(&format!("down set_properties {siid} {piid} {value}"));
    }
    #[track_caller]
    fn property(&mut self, siid: u32, piid: u32, expected: &str) {
        let v = self.get(siid, piid);
        assert_eq!(v, expected, "{} {siid}:{piid}", self.id);
    }
    /// "Establish Link".
    fn establish(&mut self) {
        self.wait_line("get_down", 4000);
        self.property(91, 1, "1");
    }
    fn reg(&self, addr: u32) -> u32 {
        let sys = &self.b.mcu.sys;
        sys.p.probe_read(sys, addr, 4)
    }
    fn flash(&self, addr: u32) -> u32 {
        self.b.mcu.mem.read32(addr)
    }
    /// The timer that clocks the fan.
    fn timer(&self) -> u32 {
        match self.id {
            "meb1" => 0x4000_0400,
            "vb4" => 0x4000_0800,
            _ => 0x4000_0000,
        }
    }
    #[track_caller]
    fn motor(&self, running: bool) {
        assert_eq!(self.reg(self.timer()) & 1 != 0, running, "{} fan timer", self.id);
    }
    fn saved(&self, addr: usize) -> u8 {
        self.b.ee.borrow().peek(addr)
    }
    /// Where the power setting is saved.
    fn power_at(&self) -> usize {
        match self.id {
            "meb1" => 0,
            "za1" => 0x1E0,
            _ => 0x4C,
        }
    }
    /// "Send Particle Sample": an H44 frame, 20 PM2.5, 80 in the third
    /// word, the index in the fourth and a flag in the last.
    fn particles(&mut self, flag: u16, index: u16) {
        {
            let mut s = self.b.pms.borrow_mut();
            (s.pm25, s.pm10, s.words[0], s.words[9]) = (20, 80, index, flag);
        }
        self.b.send_particles();
    }
}

/// "Board Boots And Exchanges MIIO".
fn boots_and_exchanges_miio(id: &str) {
    let Some(mut s) = start(id) else { return };
    s.wait_line("get_down", 4000);
    let text = s.b.host.lines_since("", 0).join("\r");
    assert!(text.contains(&format!(".{id}")), "{text}");
    assert!(!text.contains(" 91 "), "{text}");
    s.establish();
    s.run(300);
    assert!(s.b.display.counts().0 >= 6144, "display bytes {:?}", s.b.display.counts());
    if id == "za1" {
        assert_eq!(s.reg(0x4000_5804) & 63, 60);
        assert_eq!(s.reg(0x4000_581C), 300);
        assert_eq!(s.reg(0x4000_5820), 60);
        let Display::Ssd1320(d) = &s.b.display else { panic!("panel") };
        let prefix: String = d.borrow().cmd_log.iter().map(|b| format!("{b:02X}")).collect();
        assert!(prefix.contains("FD12AE200021104F22005F"), "{prefix}");
        // DMA1 channel 5 (DMA0 channel 4 here) carried whole frames in
        // three parts, and no channel reports an error.
        let parts = s.b.mcu.sys.p.f4.gd.dma_transfers.borrow().get(&(0, 4, 2048)).copied();
        assert!(parts.unwrap_or(0) >= 3, "frames by DMA");
        assert_eq!(s.reg(0x4002_0000) & 0x0888_8888, 0, "DMA errors");
        s.ask("down set_properties 2 1 true 2 5 1");
        s.property(2, 5, "1");
    } else {
        // On 4 and 4 Pro a manual level selects Manual, and 2:5 then names
        // the band of the speed. Elite keeps the two apart.
        s.ask("down set_properties 2 1 true 2 5 3 2 4 1");
        s.property(2, 4, "1");
        let four = s.four();
        s.property(2, 5, if four { "1" } else { "3" });
        if four {
            s.property(9, 9, "3");
        }
    }
    s.run(550);
    let (psc, arr, ccr) = match id {
        "meb1" => (71, 8509, 4255),
        "mb5" | "mb5a" => (71, 8927, 4463),
        "vb4" => (576, 1023, 511),
        _ => (960, 1189, 594),
    };
    let t = s.timer();
    let compare = if id == "vb4" { 0x3C } else { 0x38 };
    assert_eq!((s.reg(t + 0x28), s.reg(t + 0x2C), s.reg(t + compare)), (psc, arr, ccr));
    s.motor(true);
    assert_eq!(s.saved(s.power_at()), 1);
    let writes = s.b.ee.borrow().data_writes;
    assert_eq!(writes, match id { "meb1" => 3, "za1" => 2, _ => 5 }, "EEPROM bytes written");
    s.b.set_guard(true);
    s.run(20);
    s.motor(false);
    if s.four() {
        s.wait_event(9, 3, 2000);
        s.property(9, 6, "true");
    }
    s.b.set_guard(false);
    if s.four() {
        // Off, and closing the door does not switch it on.
        s.run(3000);
        s.motor(false);
        s.property(2, 1, "false");
        s.set(2, 1, "true");
        s.run(600);
        s.motor(true);
        s.b.set_lid(true);
        s.run(20);
        s.motor(false);
        s.wait_event(9, 4, 2000);
        s.property(9, 6, "false");
        assert_eq!(s.b.host.events_since(9, 3, 0).len(), 1);
        s.b.set_lid(false);
    }
}

/// "Two UARTs Climate And Product Controls".
fn uarts_climate_and_controls(id: &str) {
    let Some(mut s) = start(id) else { return };
    s.establish();
    s.set(2, 1, "true");
    s.particles(0, 8);
    if id == "vb4" {
        s.run(30);
        s.particles(0, 39);
    }
    s.run(60);
    if id == "za1" {
        s.property(3, 6, "20");
        s.property(3, 8, "21.5");
        let tvoc = s.get(3, 1);
        assert!(["45", "49", "55"].contains(&tvoc.as_str()), "gas index {tvoc}");
        s.set(15, 13, "true");
        s.b.gesture(&[0x1A, 0, 3, 0, 0x66]);
        s.run(100);
        s.property(2, 5, "1");
        assert_eq!(s.saved(0x45), 1);
        s.run(6000);
        let gas = s.b.gas.as_ref().unwrap().borrow();
        assert!(gas.compensations > 0);
        assert_eq!((gas.crc_errors, gas.unknown_commands), (0, 0));
    } else {
        s.property(3, 4, "20");
        s.property(3, 7, "22.0");
    }
    if id == "meb1" {
        s.property(3, 8, "8");
        s.property(3, 9, "0");
        s.particles(1, 8);
        s.run(40);
        s.property(3, 4, "20");
        s.property(3, 8, "39");
        s.property(3, 9, "4");
        s.b.set_touch(4);
        s.run(100);
        s.b.set_touch(0);
        s.run(60);
        // It was on, as in the original without stored settings.
        s.property(2, 6, "false");
        assert_eq!(s.saved(0x81), 0);
        // The line signals the touch once: held, the key is not a tap.
        let mode = s.get(2, 4);
        for locked in ["true", "false"] {
            s.b.set_touch(2);
            s.run(7300);
            s.b.set_touch(0);
            s.run(200);
            s.property(8, 1, locked);
            s.property(2, 4, &mode);
        }
    } else if s.four() {
        if id == "vb4" {
            s.property(3, 8, "39");
            s.property(3, 9, "4");
            s.set(15, 1, "6");
        } else {
            s.set(9, 5, "6");
        }
        s.property(9, 5, "6");
        assert_eq!(s.saved(0x74), if id == "vb4" { 0 } else { 170 });
        assert_eq!(s.saved(0x75), 5);
        s.set(9, 5, "11");
        s.set(2, 4, "2");
        s.run(700);
        s.property(9, 4, "600");
        if id == "vb4" {
            s.property(15, 1, "11");
        }
    }
}

/// "Verified Transfer Boots With Saved Power And Holds On Update".
fn boots_with_saved_power_and_holds_on_update(id: &str) {
    let Some(mut s) = start(id) else { return };
    let width = if s.four() { 4 } else { 1 };
    for i in 0..width {
        let at = s.power_at() + i;
        s.b.ee.borrow_mut().poke(at, u8::from(i == 0));
    }
    let before = s.flash(0x0800_8000);
    s.establish();
    // The version on the wire and the one of service 91 are the same; with
    // SIM_VERSION, the one expected.
    let full = s.get(91, 5);
    let version = full.strip_prefix('"').and_then(|v| v.strip_suffix('"')?.split_once('+')).filter(|v| v.1.len() == 8 && u32::from_str_radix(v.1, 16).is_ok()).unwrap_or_else(|| panic!("91:5 {full}")).0.to_string();
    if let Ok(v) = std::env::var("SIM_VERSION") {
        assert_eq!(version, v);
    }
    let wire: String = version.split('.').skip(1).map(|p| format!("{:02}", p.parse::<u32>().unwrap().min(99))).collect();
    let text = s.b.host.lines_since("", 0).join("\r");
    assert!(text.contains(&format!("mcu_version {wire}")), "{text}");
    s.property(2, 1, "true");
    s.run(550);
    s.motor(true);
    s.b.host.poll_update = true;
    s.run(1600);
    // They go to their loader, which is not here. The Elite takes the file itself, see
    // `elite.rs`, and first erases its place.
    s.motor(false);
    // The loader's flag of the 3H layout, in the other layouts the program itself.
    assert_eq!(s.flash(0x0800_8000), if id == "mb5a" { 0xFFFF_FF01 } else { before });
    assert_eq!(s.b.host.lines_since("model", 0).len(), 1);
    let resets: &[&str] = if id == "meb1" { &[] } else { &["SYSRESETREQ"] };
    assert_eq!(s.b.reset_log.iter().map(|r| r.1).collect::<Vec<_>>(), resets);
}

/// Not in the Robot suite: everything on the board at its own pace, 15 s.
/// The tach reaches the firmware as a speed, the sensor frames as PM2.5,
/// no bus transfer fails and the display gets no command it cannot take.
fn runs_with_every_device_live(id: &str) {
    let Some(mut s) = start_with(id, |_| {}) else { return };
    s.b.pms.borrow_mut().pm25 = 35;
    s.establish();
    s.set(2, 1, "true");
    s.run(15_000);
    s.motor(true);
    let f = s.b.fan.borrow();
    // The HAL stops the timer for a microsecond to change its frequency:
    // that is the only pause of the clock.
    assert!(f.run_episodes <= 2 && f.last_start_us < 3_000_000, "{} starts, the last at {} us", f.run_episodes, f.last_start_us);
    assert!(f.run_episodes == 1 || f.last_start_us.abs_diff(f.last_stop_us) <= 2, "a pause of the fan clock");
    let nominal = f64::from(f.clock_hz()) * 4.0;
    assert!((f.rpm() - nominal).abs() < 8.0, "{} rpm at {} Hz", f.rpm(), f.clock_hz());
    drop(f);
    assert!(s.b.fan.borrow().fg_pulses > 500);
    assert!(s.b.pms.borrow().frames_sent >= 15);
    s.property(3, if id == "za1" { 6 } else { 4 }, "35");
    assert_eq!(s.get(91, 3).parse::<u32>().unwrap() & !(1 << 5), 0, "faults");
    let (_, unknown, ignored) = s.b.display.counts();
    assert_eq!((unknown, ignored), (0, 0), "display commands");
    assert!(s.b.display.on());
    assert!(s.b.display.frame().iter().any(|&p| p != 0), "a picture");
    assert!(s.b.reset_log.is_empty());
}

/// The reader is optional, and the top Favorite level needs a tag.
fn top_favorite_needs_a_tag(id: &str) {
    for (reader, tag, rpm) in [(false, false, Some("600")), (true, true, None)] {
        let Some(mut s) = start_with(id, |o| (o.reader, o.filter_tag) = (reader, tag)) else { return };
        s.establish();
        s.set(2, 1, "true");
        s.run(1000);
        s.set(9, 5, "11");
        s.set(2, 4, "2");
        s.run(700);
        let v = s.get(9, 4);
        match rpm {
            Some(r) => assert_eq!(v, r, "no reader"),
            None => assert!(v.parse::<u32>().unwrap() > 600, "with a tag: {v}"),
        }
    }
}

/// The 4 and 4 Pro with a filter tag.
fn four(id: &str, f: impl FnOnce(&mut ProductOptions)) -> Option<Sim> {
    start_with(id, |o| {
        o.filter_tag = true;
        f(o);
    })
}

fn four_reads_particles_through_the_sensor_line(id: &str) {
    let Some(mut s) = four(id, |_| {}) else { return };
    s.establish();
    s.run(9000);
    let asleep = s.b.pms.borrow().frames_sent;
    s.run(10_000);
    assert_eq!(s.b.pms.borrow().frames_sent, asleep, "the sensor runs while the unit is off");
    s.set(2, 1, "true");
    s.run(4000);
    assert!(s.b.pms.borrow().frames_sent > asleep + 2);
    s.property(3, 4, "86");
    s.property(2, 2, "0");
    // Silent for good: a fault, but not at once.
    s.b.pms.borrow_mut().enabled = false;
    s.run(4000);
    s.property(2, 2, "0");
    s.run(14_000);
    s.property(2, 2, "1");
    s.b.pms.borrow_mut().enabled = true;
    s.run(2500);
    s.property(2, 2, "0");
}

/// 91:4 is the program in the transfer file, 91:6 the controller's ID words.
fn describes_its_program(id: &str) {
    let Some(mut s) = start(id) else { return };
    let Some(file) = image::file() else { return };
    let program = match id {
        "meb1" => &file[8..file.len() - 4],
        // The head of the 3H layout counts itself but for its first two words.
        "mb5a" => &file[8..file.len() - 4],
        _ => &file[..file.len() - 6],
    };
    let crc = program.iter().fold(0u32, |crc, &b| {
        (0..8).fold(crc ^ u32::from(b), |c, _| c >> 1 ^ (0xEDB8_8320 & (c & 1).wrapping_neg()))
    });
    s.establish();
    let len = program.len() + if id == "mb5a" { 8 } else { 0 };
    s.property(91, 4, &format!("\"{len},{crc:08x}\""));
    let at = if matches!(id, "meb1" | "mb5a") { 0x1FFF_7A10 } else { 0x1FFF_F7E8 };
    let uid: String = (0..3).flat_map(|i| s.flash(at + 4 * i).to_le_bytes()).map(|b| format!("{b:02x}")).collect();
    s.property(91, 6, &format!("\"{uid}\""));
}

/// Ionizer, plasma and UV go off within a millisecond of an opening door.
fn stops_charging_at_an_open_door(id: &str) {
    let Some(mut s) = start(id) else { return };
    let pins: &[(u8, u8)] = if id == "meb1" { &[(2, 11), (1, 3)] } else { &[(2, 13)] };
    let on = |s: &Sim| pins.iter().filter(|p| s.b.mcu.sys.p.f4.level(p.0, p.1)).count();
    s.establish();
    // At different moments of the main loop, which would be too late in most of them.
    for shift in 0..8 {
        s.set(2, 1, "true");
        s.run(2000 + shift);
        assert_eq!(on(&s), pins.len(), "outputs of a running unit");
        s.b.set_guard(true);
        s.run(1);
        assert_eq!(on(&s), 0, "outputs behind an open door");
        s.b.set_guard(false);
        s.run(1000);
    }
}

/// Two keys held for eight seconds: our companion never gets `restore`, which it
/// takes for a factory reset.
fn two_keys_leave_our_companion_alone(id: &str) {
    let Some(mut s) = start(id) else { return };
    s.establish();
    assert_eq!(s.get(91, 1), "1");
    let press = |s: &mut Sim, down: bool| {
        if s.b.touch.is_some() {
            s.b.set_touch(if down { 6 } else { 0 });
        } else {
            s.b.set_key(0, down);
            s.b.set_key(1, down);
        }
    };
    press(&mut s, true);
    s.run(8000);
    press(&mut s, false);
    s.run(2000);
    assert!(s.b.host.lines_since("restore", 0).is_empty(), "restore to our companion");
}

/// Elite and Smartmi: the particle sensor runs with the unit, and the Elite's motor
/// has its supply before the clock and loses its release at an open door.
fn powers_its_sensor_and_motor(id: &str) {
    let Some(mut s) = start_with(id, |o| o.filter_tag = true) else { return };
    let elite = id == "meb1";
    let sensor = if elite { (0, 0) } else { (0, 15) };
    let level = |s: &Sim, pin: (u8, u8)| s.b.mcu.sys.p.f4.level(pin.0, pin.1);
    let (supply, release) = ((3, 2), (2, 0));
    s.establish();
    s.run(3000);
    assert!(!level(&s, sensor), "the sensor runs with the unit off");
    s.set(2, 1, "true");
    let (mut supplied, mut clocked) = (None, None);
    for ms in 0..1000 {
        s.run(1);
        if level(&s, supply) {
            supplied.get_or_insert(ms);
        }
        if s.b.fan.borrow().clock_hz() > 0 {
            clocked.get_or_insert(ms);
        }
    }
    assert!(level(&s, sensor), "the sensor sleeps with the unit on");
    if elite {
        let lead = clocked.unwrap() - supplied.unwrap();
        assert!((270..=350).contains(&lead), "supply {lead} ms ahead of the clock");
        assert!(level(&s, release));
        s.b.set_guard(true);
        s.run(60);
        assert!(!level(&s, release) && level(&s, supply));
        assert_eq!(s.b.fan.borrow().clock_hz(), 0);
        s.b.set_guard(false);
        s.run(1000);
        assert!(!level(&s, release), "released although the unit is off");
        s.set(2, 1, "true");
        s.run(1000);
        assert!(level(&s, release) && level(&s, supply));
    }
    s.set(2, 1, "false");
    s.run(500);
    assert_eq!(level(&s, sensor), !elite, "only the Smartmi lets it run on");
    assert!(!elite || !level(&s, supply));
    s.run(2500);
    assert!(!level(&s, sensor));
}

/// PM1.0, PM10, the sensor's fan and its kind. The 4 and 4 Pro take all three kinds.
fn names_its_particle_sensor(id: &str) {
    let Some(mut s) = start_with(id, |o| o.filter_tag = true) else { return };
    {
        let mut p = s.b.pms.borrow_mut();
        (p.header, p.pm1, p.pm25, p.pm10, p.words[0]) = (0x44, 7, 12, 21, 9);
    }
    s.establish();
    s.set(2, 1, "true");
    s.run(5000);
    for (piid, value) in [(14, "\"H44\""), (10, "7"), (11, "21"), (12, "-4004"), (13, "-4004"), (2, "103")] {
        s.property(91, piid, value);
    }
    if !s.four() {
        return;
    }
    s.b.pms.borrow_mut().header = 0x42;
    s.run(5000);
    for (piid, value) in [(14, "\"H42\""), (10, "7"), (11, "21"), (12, "9"), (2, "111")] {
        s.property(91, piid, value);
    }
    {
        let mut p = s.b.pms.borrow_mut();
        (p.header, p.pm25) = (0x43, 300);
    }
    // Three questions, a second of low line, then its calibration of 1.15 is out.
    s.run(12_000);
    for (piid, value) in [(14, "\"H43\""), (10, "-4004"), (11, "-4004"), (12, "-4004"), (13, "\"00000001000200030004\""), (2, "115")] {
        s.property(91, piid, value);
    }
    s.property(3, 4, "260");
    assert_eq!(s.b.pms.borrow().requests, 3);
    s.run(20_000);
    assert_eq!(s.b.pms.borrow().requests, 3, "asked again");
    s.property(2, 2, "0");
}

/// A dark display lets the sensor sleep: it may not hide a dead one.
fn four_notices_a_dead_sensor_in_the_dark(id: &str) {
    let Some(mut s) = four(id, |_| {}) else { return };
    s.b.pms.borrow_mut().pm25 = 200;
    s.establish();
    s.set(2, 1, "true");
    s.run(8000);
    s.set(13, 2, "0");
    s.run(5000);
    let fast: u32 = s.get(9, 4).parse().unwrap();
    s.b.pms.borrow_mut().enabled = false;
    s.run(200_000);
    s.property(3, 4, "200");
    s.property(2, 2, "0");
    s.run(80_000);
    s.property(2, 2, "1");
    s.property(3, 4, "-4004");
    assert!(s.get(9, 4).parse::<u32>().unwrap() < fast);
    s.b.pms.borrow_mut().enabled = true;
    s.run(130_000);
    s.property(2, 2, "0");
    s.property(3, 4, "200");
}

/// Out of reach without an opened door, past the time of a write.
fn four_leaves_a_silent_tag_alone(id: &str) {
    let Some(mut s) = four(id, |_| {}) else { return };
    let reader = s.b.rfid.clone().unwrap();
    s.establish();
    s.set(2, 1, "true");
    s.run(200_000);
    let tag = reader.borrow_mut().tag.take();
    let before = reader.borrow().transceives;
    s.run(150_000);
    let tried = reader.borrow().transceives - before;
    assert!((1..=3).contains(&tried), "{tried} frames");
    assert!(!reader.borrow().field_on());
    // The filter is not missing, and its use goes on.
    s.property(2, 2, "0");
    reader.borrow_mut().tag = tag;
    s.run(280_000);
    let r = reader.borrow();
    let used = r.tag.as_ref().unwrap().word(8);
    assert!((890..=920).contains(&used), "{used}");
    assert!(!r.field_on());
}

/// The filter tag's reader, silent while it hangs.
struct Hanging {
    reader: Rc<RefCell<Clrc663>>,
    hangs: Rc<Cell<bool>>,
    refused: Rc<Cell<u32>>,
}
impl I2cDevice for Hanging {
    fn start(&mut self, sys: &System, read: bool) -> bool {
        if self.hangs.get() {
            self.refused.set(self.refused.get() + 1);
            return false;
        }
        self.reader.borrow_mut().start(sys, read)
    }
    fn write(&mut self, sys: &System, byte: u8) -> bool {
        self.reader.borrow_mut().write(sys, byte)
    }
    fn read(&mut self, sys: &System) -> u8 {
        self.reader.borrow_mut().read(sys)
    }
    fn stop(&mut self, sys: &System) {
        self.reader.borrow_mut().stop(sys);
    }
}

fn four_resets_a_hanging_reader(id: &str) {
    // A hang that a reset ends, one that it does not, and one with a door.
    for (cured, door) in [(true, false), (false, false), (true, true)] {
        let Some(mut s) = four(id, |_| {}) else { return };
        let reader = s.b.rfid.clone().unwrap();
        let (hangs, refused) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
        let reset = s.b.product.reader_reset;
        for bus in s.b.mcu.sys.p.f4.i2c_devs.borrow_mut().iter_mut() {
            for d in bus.iter_mut().filter(|d| d.0 == 0x28) {
                d.1 = Rc::new(RefCell::new(Hanging { reader: reader.clone(), hangs: hangs.clone(), refused: refused.clone() }));
            }
        }
        let used = || reader.borrow().tag.as_ref().unwrap().word(8);
        // Fine steps: the reset pulse takes 10 ms.
        let watch = |s: &mut Sim, ms: u64| {
            for _ in 0..ms / 5 {
                s.run(5);
                if cured && s.b.mcu.sys.p.f4.level(reset.0, reset.1) {
                    hangs.set(false);
                }
            }
        };
        s.establish();
        s.set(2, 1, "true");
        s.run(3000);
        hangs.set(true);
        if door {
            s.b.set_guard(true);
            s.run(300);
            s.b.set_guard(false);
            watch(&mut s, 1500);
            assert!(!hangs.get());
            s.property(4, 1, "100");
            s.property(2, 2, "0");
            continue;
        }
        s.run(290_000);
        assert_eq!(used(), 0);
        watch(&mut s, 15_000);
        // Written at once after the reset, or left for the next time.
        assert_eq!(used() > 400, cured, "{}", used());
        assert_eq!(hangs.get(), !cured);
        s.property(2, 2, "0");
        s.property(4, 1, "100");
        let before = refused.get();
        s.run(20_000);
        assert!(refused.get() <= before, "no search: {} starts refused", refused.get() - before);
        assert!(!reader.borrow().field_on());
    }
}

fn four_stays_off_after_an_open_door(id: &str) {
    let rail = if id == "vb4" { (1, 5) } else { (2, 3) };
    let Some(mut s) = four(id, |_| {}) else { return };
    let level = |s: &Sim| s.b.mcu.sys.p.f4.level(rail.0, rail.1);
    s.establish();
    for (lid, event) in [(false, 3), (true, 4)] {
        let set = |s: &mut Sim, open| if lid { s.b.set_lid(open) } else { s.b.set_guard(open) };
        s.set(2, 1, "true");
        s.run(3000);
        s.motor(true);
        assert!(level(&s));
        set(&mut s, true);
        s.run(20);
        s.motor(false);
        s.wait_event(9, event, 2000);
        s.property(2, 1, "false");
        assert_eq!(level(&s), !lid, "motor output");
        // Refused while open.
        let r = s.ask("down set_properties 2 1 true");
        assert!(r.starts_with("result 2 1 1"), "{r}");
        s.run(500);
        s.motor(false);
        set(&mut s, false);
        s.run(5000);
        s.motor(false);
        s.property(2, 1, "false");
    }
    assert_eq!(s.b.host.events_since(9, 3, 0).len(), 1);
    assert_eq!(s.b.host.events_since(9, 4, 0).len(), 1);
}

/// The frames that reach the panel are the reference pictures of the model.
fn shows_the_pictures_of_the_model(id: &str) {
    let Some(mut s) = start(id) else { return };
    let model = match id {
        "mb5" | "mb5a" => "4",
        "vb4" => "4pro",
        "meb1" => "elite",
        _ => "za1",
    };
    s.establish();
    s.set(2, 1, "true");
    // Past the boot logo and the filter.
    s.run(8000);
    let shown = |s: &Sim, name: &str| {
        let path = format!("{}/../golden/ui/{model}_{name}.png", env!("CARGO_MANIFEST_DIR"));
        let png = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let (_, _, golden) = read_png_gray8(&png).expect("a gray PNG");
        let diff = s.b.display.frame().iter().zip(&golden).filter(|(a, b)| a != b).count();
        assert_eq!(diff, 0, "{id}: {diff} pixels differ from {name}");
    };
    let door = if id == "meb1" { "cover" } else { "door" };
    s.b.set_guard(true);
    s.run(300);
    shown(&s, door);
    s.b.set_guard(false);
    s.run(300);
    if s.four() {
        s.b.set_lid(true);
        s.run(300);
        shown(&s, "cover");
    }
}

fn four_needs_a_readable_tag_above_600(id: &str) {
    // A tag, none, and one that refuses the password.
    for (tag, wrong) in [(true, false), (false, false), (true, true)] {
        let Some(mut s) = four(id, |o| o.filter_tag = tag) else { return };
        if wrong {
            s.b.rfid.as_ref().unwrap().borrow_mut().tag.as_mut().unwrap().password = Password::Fixed([1, 2, 3, 4]);
        }
        let fits = tag && !wrong;
        s.establish();
        s.set(2, 1, "true");
        s.run(6000);
        s.property(2, 2, if fits { "0" } else { "4" });
        // Particles at 86: band 3.
        for mode in ["0", "2"] {
            s.set(9, 5, "11");
            s.set(2, 4, mode);
            s.run(3000);
            let v: u32 = s.get(9, 4).parse().unwrap();
            assert_eq!(v > 600, fits, "{id} mode {mode}: {v}");
            assert!(v >= 600);
        }
        s.property(4, 1, if fits { "100" } else { "-4004" });
        s.property(4, 4, if fits { "291" } else { "-4004" });
    }
}

fn four_counts_the_filter_on_its_tag(id: &str) {
    let Some(mut s) = four(id, |_| {}) else { return };
    let reader = s.b.rfid.clone().unwrap();
    reader.borrow_mut().tag.as_mut().unwrap().set_word(8, 7200);
    let used = || reader.borrow().tag.as_ref().unwrap().word(8);
    s.establish();
    s.set(2, 1, "true");
    s.run(3000);
    s.property(4, 3, "2");
    s.run(290_000);
    assert_eq!(used(), 7200, "written too early");
    s.run(15_000);
    // 1.5 a second in this air, but the first seconds without a reading.
    let now = used();
    assert!((7640..=7651).contains(&now), "{now}");
    let r = reader.borrow();
    let writes = &r.tag.as_ref().unwrap().writes;
    assert_eq!(writes.iter().map(|w| w.0).collect::<Vec<_>>(), [8], "one page, once");
    assert!(!r.field_on());
    drop(r);
    // Another filter counts from what its tag says.
    s.b.set_guard(true);
    s.run(200);
    reader.borrow_mut().tag.as_mut().unwrap().set_word(8, 3600 * 700);
    s.b.set_guard(false);
    s.run(1500);
    s.property(4, 1, "90");
    s.property(4, 3, "700");
}

/// The tag's UID and description, as read and as reported.
fn four_describes_its_filter(id: &str) {
    let Some(mut s) = four(id, |_| {}) else { return };
    let pages = [[0xA1, 0x02, 0x0C, 0xFF], *b"0011", [0x17, 0x0B, 0x05, 0x00], [0, 1, 0xFE, 0x20]];
    s.b.rfid.as_ref().unwrap().borrow_mut().tag.as_mut().unwrap().pages[4..8].copy_from_slice(&pages);
    s.establish();
    s.run(2000);
    let uid = s.b.rfid.as_ref().unwrap().borrow().tag.as_ref().unwrap().uid();
    let hex = |b: &mut dyn Iterator<Item = u8>| b.map(|b| format!("{b:x}")).collect::<Vec<_>>().join(":");
    let uid = hex(&mut uid.into_iter().rev());
    // 4 Pro reads page 5 as a number, 4 gives its bytes.
    let product = if id == "vb4" { "11" } else { "30:30:31:31" };
    for (piid, value) in [(1, uid.as_str()), (2, "a1:2:c:ff"), (3, product), (4, "17:b:5:0"), (5, "0:1:fe:20")] {
        s.property(12, piid, &format!("\"{value}\""));
    }
    assert!(s.ask("down set_properties 12 3 5").ends_with("12 3 -4003"));
    let sent = s.b.host.lines_since("properties_changed", 0).join(" ");
    assert!(sent.contains(&format!(" 12 1 \"{uid}\"")), "{sent}");
    assert_eq!(sent.contains(" 12 3 "), id == "vb4", "{sent}");
    for quiet in [" 12 2 ", " 12 4 ", " 12 5 "] {
        assert!(!sent.contains(quiet), "{quiet} in {sent}");
    }
    // Other filters, then none. Each byte is a decimal place, 0 if no digit.
    for (page, number, bytes) in [
        (*b"0050", "50", "30:30:35:30"),
        (*b"\0\x0073", "73", "0:0:37:33"),
        (*b"73\0\0", "7300", "37:33:0:0"),
        ([1, 2, 3, 4], "0", "1:2:3:4"),
    ] {
        s.b.set_guard(true);
        s.run(500);
        s.b.rfid.as_ref().unwrap().borrow_mut().tag.as_mut().unwrap().pages[5] = page;
        s.b.set_guard(false);
        s.run(3000);
        let value = if id == "vb4" { number } else { bytes };
        s.property(12, 3, &format!("\"{value}\""));
    }
    s.b.set_guard(true);
    s.run(500);
    s.b.rfid.as_ref().unwrap().borrow_mut().tag = None;
    s.b.set_guard(false);
    s.run(3000);
    s.property(12, 1, "\"0:0:0:0:0:0:0\"");
    s.property(12, 2, "\"0:0:0:0\"");
    s.property(12, 3, if id == "vb4" { "\"0\"" } else { "\"0:0:0:0\"" });
}

/// An EEPROM word that is no favorite speed stays as it is until a favorite is
/// chosen.
fn four_keeps_an_unknown_favorite_word(id: &str) {
    for word in [u32::MAX, 199, 70_000] {
        let bytes = word.to_le_bytes();
        let blank = {
            let Some(s) = four(id, |_| {}) else { return };
            let ee = s.b.ee.borrow();
            let mut image: Vec<u8> = (0..0x800).map(|i| ee.peek(i)).collect();
            image[0x74..0x78].copy_from_slice(&bytes);
            image
        };
        let before = blank.clone();
        let mut s = four(id, |o| o.eeprom = Some(blank)).unwrap();
        s.establish();
        s.set(8, 1, "true");
        s.run(1500);
        let changed: Vec<usize> = (0..0x800).filter(|&i| s.saved(i) != before[i]).collect();
        assert!(!changed.is_empty() && changed.iter().all(|i| (0x54..0x58).contains(i)), "{word}: {changed:x?}");
        s.set(9, 5, "3");
        s.run(1500);
        let saved = u32::from_le_bytes(std::array::from_fn(|i| s.saved(0x74 + i)));
        assert_eq!(saved, if id == "vb4" { 900 } else { 1050 });
    }
}

/// The brightness key held for 7 s: an original host is told to forget its
/// network, ours is asked for a pairing window instead.
fn four_resets_the_network_of_an_original_host(id: &str) {
    let hold = |s: &mut Sim, ms: u64| {
        let t = s.b.now_ps();
        s.b.keys[2].borrow_mut().press_for(t, ms);
        s.run(ms + 1500);
    };
    let restores = |s: &Sim| s.b.host.lines_since("restore", 0).len();
    let Some(mut s) = four(id, |_| {}) else { return };
    s.wait_line("get_down", 4000);
    s.run(5000);
    hold(&mut s, 7300);
    assert_eq!(restores(&s), 0, "too early to know the host");
    s.run(25_000);
    hold(&mut s, 6700);
    assert_eq!(restores(&s), 0, "let go too early");
    hold(&mut s, 7300);
    assert_eq!(restores(&s), 1);
    assert!(s.b.host.events_since(91, 1, 0).is_empty());

    let mut s = four(id, |_| {}).unwrap();
    s.establish();
    s.run(40_000);
    hold(&mut s, 7300);
    assert_eq!((restores(&s), s.b.host.events_since(91, 1, 0).len()), (0, 1));
    // Quiet for a while, and back.
    s.b.host.silent = true;
    s.run(10_000);
    hold(&mut s, 7300);
    s.b.host.silent = false;
    s.run(40_000);
    hold(&mut s, 7300);
    assert_eq!(restores(&s), 0);
}

/// What the original also answers but never reports, save for the host's writes.
fn four_answers_the_rest_of_the_specification(id: &str) {
    let Some(mut s) = four(id, |o| o.after_reset = AfterReset::Boot) else { return };
    let page = |s: &Sim, v: [u8; 4]| s.b.rfid.as_ref().unwrap().borrow_mut().tag.as_mut().unwrap().pages[5] = v;
    page(&s, *b"0011");
    s.b.pms.borrow_mut().pm25 = 12;
    s.establish();
    s.run(2000);
    s.property(9, 8, "0");
    s.property(9, 10, "-1");
    s.property(11, 3, "0");
    // The PM2.5 band alone: the coarse index does not count.
    s.set(2, 1, "true");
    s.b.pms.borrow_mut().words[0] = 100;
    for (pm, band) in [(20, "0"), (30, "1"), (50, "2"), (90, "3"), (130, "4"), (200, "5")] {
        s.b.pms.borrow_mut().pm25 = pm;
        s.run(2500);
        s.property(11, 3, band);
    }
    // Counts down in seconds.
    assert!(s.ask("down set_properties 11 4 -1").ends_with("11 4 -4005"));
    s.set(11, 4, "60");
    s.run(10_000);
    let left: i32 = s.get(11, 4).parse().unwrap();
    assert!((48..=51).contains(&left), "{left}");
    let areas = s.get(9, 12);
    if id == "vb4" {
        assert!(areas.starts_with("\"10~17,") && areas.ends_with(",35~60\""), "{areas}");
        s.b.set_guard(true);
        s.run(500);
        page(&s, *b"0050");
        s.b.set_guard(false);
        s.run(2000);
        let areas = s.get(9, 12);
        assert!(areas.starts_with("\"7~13,") && areas.ends_with(",28~48\""), "{areas}");
    } else {
        assert_eq!(areas, "-4001");
    }
    for read_only in ["9 8", "11 3"] {
        assert!(s.ask(&format!("down set_properties {read_only} 1")).ends_with("-4003"));
    }
    // The country is saved, and read again at the next start.
    s.set(9, 10, "44");
    s.run(1500);
    s.property(9, 10, "44");
    let image: Vec<u8> = (0..0x800).map(|i| s.saved(i)).collect();
    assert_eq!(image[0x98..0x9C], [44, 0, 0, 0]);
    let mut s = four(id, |o| o.eeprom = Some(image)).unwrap();
    s.establish();
    s.property(9, 10, "44");
}

/// 9:2 is the speed of Favorite, 9:5 its level or 12, 2:5 the band of the
/// requested speed, 9:9 the manual level.
fn four_runs_at_a_favorite_speed(id: &str) {
    let Some(mut s) = four(id, |_| {}) else { return };
    s.establish();
    let vb4 = id == "vb4";
    let (low, medium, level4, top) = if vb4 { (860, 1050, 1050, 1650) } else { (900, 1250, 1250, 2000) };
    s.ask("down set_properties 2 1 true 2 4 2 9 5 4");
    s.run(1500);
    s.property(9, 2, &level4.to_string());
    for (rpm, level, band) in [(low, "2", "1"), (low + 1, "12", "2"), (medium, "4", "2"), (medium + 1, "12", "3"), (1111, "12", if vb4 { "3" } else { "2" })] {
        s.set(9, 2, &rpm.to_string());
        s.run(700);
        s.property(9, 2, &rpm.to_string());
        s.property(9, 5, level);
        s.property(2, 5, band);
        s.property(9, 4, &rpm.to_string());
        s.property(2, 4, "2");
    }
    // It is saved, and other modes leave it alone.
    let saved = u32::from_le_bytes(std::array::from_fn(|i| s.saved(0x74 + i)));
    assert_eq!(saved, 1111);
    s.set(9, 9, "1");
    s.run(700);
    for (siid, piid, value) in [(2, 4, "3"), (2, 5, "1"), (9, 9, "1"), (9, 2, "1111")] {
        s.property(siid, piid, value);
    }
    s.ask("down set_properties 2 4 2");
    s.run(700);
    s.set(2, 5, "2");
    s.run(700);
    s.property(2, 4, "3");
    s.property(9, 9, "2");
    // The motor keeps to its own range.
    s.set(2, 4, "2");
    s.set(9, 2, "2300");
    s.run(700);
    s.property(9, 2, "2300");
    s.property(9, 4, &top.to_string());
    for bad in ["199", "2301", "-5", "70000", "true"] {
        assert!(s.ask(&format!("down set_properties 9 2 {bad}")).ends_with("9 2 -4005"), "{bad}");
    }
    // The band stays when the unit goes off.
    s.set(2, 1, "false");
    s.run(700);
    s.property(2, 5, "3");
    s.property(9, 2, "2300");
}

fn four_shows_the_air_in_two_lights(id: &str) {
    let Some(mut s) = four(id, |_| {}) else { return };
    let duty = |s: &Sim| {
        let d: Vec<u32> = s.b.indicators.iter().map(|i| (i.borrow().duty() * 100.0).round() as u32).collect();
        // The 4 Pro's first one is not used.
        if d.len() == 3 { if id == "vb4" { (d[1], d[2]) } else { (d[0], d[2]) } } else { panic!("{d:?}") }
    };
    s.establish();
    s.run(1000);
    assert_eq!(duty(&s), (0, 0));
    s.set(2, 1, "true");
    s.set(13, 2, "2");
    for (pm, full, dim) in [(10, (4, 0), (3, 0)), (30, (6, 9), (2, 3)), (50, (1, 9), (1, 4)), (120, (0, 7), (0, 3))] {
        s.b.pms.borrow_mut().pm25 = pm;
        s.run(2500);
        assert_eq!(duty(&s), full, "{pm}");
        s.set(13, 2, "1");
        s.run(300);
        assert_eq!(duty(&s), dim, "{pm}");
        s.set(13, 2, "2");
    }
    s.set(2, 1, "false");
    s.run(300);
    assert_eq!(duty(&s), (0, 0));
}

/// Auto runs the speeds of the original for each reading, on the way up and down:
/// PM2.5, then the clock of the fan in Hz.
fn auto_steps_are_those_of_the_original(id: &str) {
    let Some(mut s) = start_with(id, |o| o.filter_tag = true) else { return };
    // How long the original can take, with the ramp of the motor.
    let (steps, limit): (&[(u16, u32)], u64) = match id {
        "meb1" => (&[(20, 118), (21, 225), (35, 225), (36, 288), (55, 288), (56, 313), (100, 313), (101, 350), (150, 350), (151, 425), (150, 350), (100, 313), (55, 288), (35, 225), (20, 118)], 8000),
        "vb4" => (&[(20, 122), (21, 215), (35, 215), (36, 225), (55, 225), (56, 262), (100, 262), (101, 340), (149, 340), (150, 412), (149, 340), (100, 262), (55, 225), (35, 215), (20, 122)], 4000),
        "za1" => (&[(20, 105), (21, 160), (35, 160), (36, 312), (40, 312), (41, 352), (55, 352), (56, 425), (150, 425), (151, 538), (150, 425), (55, 352), (40, 312), (35, 160), (20, 105)], 4000),
        // Within 7 of a limit a change ends one step early. From 17 to 20 see below.
        _ => (&[(18, 112), (35, 112), (36, 225), (17, 225), (20, 225), (16, 112), (43, 262), (55, 262), (63, 312), (17, 312), (16, 112), (63, 312), (35, 262), (16, 112), (101, 312), (108, 375), (56, 375), (55, 312), (158, 500), (101, 500), (100, 375), (143, 375)], 12_500),
    };
    s.b.pms.borrow_mut().pm25 = steps[0].0;
    s.establish();
    s.set(2, 1, "true");
    for (pm, hz) in steps {
        s.b.pms.borrow_mut().pm25 = *pm;
        s.run(limit);
        let clock = s.b.fan.borrow().clock_hz();
        // From 17 to 20 the original 4 keeps any speed, also a high one after a drop. Ours
        // goes to the second step.
        let ours = if id.starts_with("mb5") && *pm == 17 { 225 } else { *hz };
        assert!(clock.abs_diff(ours) <= 1, "{id} at {pm}: {clock} Hz, wanted {ours}, the original {hz}");
    }
}

/// Elite and Smartmi: three channels show the air, the others light the keys.
fn panel_shows_the_air_and_lights_its_keys(id: &str) {
    let Some(mut s) = start_with(id, |o| o.filter_tag = true) else { return };
    let duty = |s: &Sim| -> Vec<u32> { s.b.indicators.iter().map(|i| (i.borrow().duty() * 100.0).round() as u32).collect() };
    let elite = id == "meb1";
    // Per PM2.5 the lights at full and at reduced brightness.
    let bands: [(u16, &[u32], &[u32]); 4] = if elite {
        [(10, &[0, 0, 70, 100, 100], &[0, 0, 14, 10, 10]), (30, &[100, 50, 40, 100, 100], &[20, 10, 8, 10, 10]), (50, &[100, 15, 5, 100, 100], &[20, 3, 1, 10, 10]), (120, &[0, 100, 0, 100, 100], &[0, 20, 0, 10, 10])]
    } else {
        [(10, &[30, 0, 0, 70], &[15, 0, 0, 50]), (30, &[30, 0, 0, 70], &[15, 0, 0, 50]), (50, &[0, 30, 0, 70], &[0, 15, 0, 50]), (120, &[0, 0, 30, 70], &[0, 0, 15, 50])]
    };
    let (dark, off): (&[u32], &[u32]) = if elite { (&[0, 0, 0, 10, 10], &[0, 0, 0, 0, 10]) } else { (&[0, 0, 0, 10], &[0, 0, 0, 10]) };
    // The Smartmi counts its brightness down.
    let (brightness, [bright, dimmed, none]) = if elite { ((13, 2), ["2", "1", "0"]) } else { ((6, 1), ["0", "1", "2"]) };
    // Nothing flashes before the settings are known.
    for _ in 0..400 {
        s.run(5);
        assert!(duty(&s)[..3] == [0; 3] && (duty(&s) == off || duty(&s).iter().all(|d| *d == 0)), "{:?}", duty(&s));
    }
    s.establish();
    s.set(2, 1, "true");
    s.set(brightness.0, brightness.1, bright);
    for (pm, full, dim) in bands {
        s.b.pms.borrow_mut().pm25 = pm;
        s.run(2500);
        for (level, expected) in [(dimmed, dim), (none, dark), (bright, full)] {
            s.set(brightness.0, brightness.1, level);
            s.run(300);
            assert_eq!(duty(&s), expected, "{id} at {pm}, brightness {level}");
        }
    }
    let lit = bands[3].1;
    s.b.set_guard(true);
    s.run(100);
    assert_eq!(duty(&s), off, "open door");
    s.b.set_guard(false);
    s.set(2, 1, "true");
    s.run(4000);
    assert_eq!(duty(&s), lit);
    s.set(2, 1, "false");
    s.run(300);
    assert_eq!(duty(&s), off, "switched off");
    // A motor that stands still for good: the panel shows the fault, the light no air.
    s.set(2, 1, "true");
    s.run(4000);
    let now = s.b.now_ps();
    s.b.fan.borrow_mut().set_stalled(now, true);
    let mut waited = 0;
    while s.get(91, 3).parse::<u32>().unwrap() & 2 == 0 {
        s.run(1000);
        waited += 1;
        assert!(waited < 200, "the motor fault does not latch");
    }
    s.run(300);
    assert_eq!(duty(&s), off, "motor fault");
    s.run(3000);
    let line = if elite { (0, 0) } else { (0, 15) };
    assert!(!s.b.mcu.sys.p.f4.level(line.0, line.1), "the sensor runs on after the motor fault");
}

macro_rules! fours {
    ($($id:ident),*) => {$(
        mod $id {
            const ID: &str = stringify!($id);
            #[test]
            fn reads_particles_through_the_sensor_line() {
                crate::four_reads_particles_through_the_sensor_line(ID);
            }
            #[test]
            fn notices_a_dead_sensor_in_the_dark() {
                crate::four_notices_a_dead_sensor_in_the_dark(ID);
            }
            #[test]
            fn resets_a_hanging_reader() {
                crate::four_resets_a_hanging_reader(ID);
            }
            #[test]
            fn leaves_a_silent_tag_alone() {
                crate::four_leaves_a_silent_tag_alone(ID);
            }
            #[test]
            fn stays_off_after_an_open_door() {
                crate::four_stays_off_after_an_open_door(ID);
            }
            #[test]
            fn needs_a_readable_tag_above_600() {
                crate::four_needs_a_readable_tag_above_600(ID);
            }
            #[test]
            fn counts_the_filter_on_its_tag() {
                crate::four_counts_the_filter_on_its_tag(ID);
            }
            #[test]
            fn shows_the_air_in_two_lights() {
                crate::four_shows_the_air_in_two_lights(ID);
            }
        }
    )*};
}
mod family {
    fours!(mb5, mb5a, vb4);
}

macro_rules! products {
    ($($id:ident),*) => {$(
        mod $id {
            use super::*;
            const ID: &str = stringify!($id);
            #[test]
            fn board_boots_and_exchanges_miio() {
                boots_and_exchanges_miio(ID);
            }
            #[test]
            fn two_uarts_climate_and_product_controls() {
                uarts_climate_and_controls(ID);
            }
            #[test]
            fn saved_power_and_update_hold() {
                boots_with_saved_power_and_holds_on_update(ID);
            }
            #[test]
            fn runs_with_every_device_live() {
                super::runs_with_every_device_live(ID);
            }
            #[test]
            fn describes_its_program() {
                super::describes_its_program(ID);
            }
            #[test]
            fn two_keys_leave_our_companion_alone() {
                super::two_keys_leave_our_companion_alone(ID);
            }
            #[test]
            fn names_its_particle_sensor() {
                super::names_its_particle_sensor(ID);
            }
            #[test]
            fn auto_steps_are_those_of_the_original() {
                super::auto_steps_are_those_of_the_original(ID);
            }
            #[test]
            fn shows_the_pictures_of_the_model() {
                super::shows_the_pictures_of_the_model(ID);
            }
        }
    )*};
}
products!(meb1, mb5, mb5a, vb4, za1);

#[test]
fn meb1_shows_the_air_and_lights_its_keys() {
    panel_shows_the_air_and_lights_its_keys("meb1");
}
#[test]
fn za1_shows_the_air_and_lights_its_keys() {
    panel_shows_the_air_and_lights_its_keys("za1");
}
/// The Elite's plasma stays off in Sleep until it is switched on there. The steps, the
/// output and the two bytes in the memory are those of the original.
#[test]
fn meb1_keeps_its_plasma_out_of_sleep() {
    for steps in [
        &[("2 4 1", false, 1, 1), ("2 6 false", false, 1, 1), ("2 4 2", true, 1, 1), ("2 4 3", true, 1, 1), ("2 4 1", false, 1, 1)][..],
        &[("2 4 1", false, 1, 1), ("2 6 true", true, 1, 0), ("2 4 0", true, 1, 0), ("2 4 1", true, 1, 0), ("2 6 false", false, 1, 1), ("2 4 0", true, 1, 1)],
        &[("2 6 false", false, 0, 1), ("2 4 1", false, 0, 1), ("2 6 true", true, 1, 0), ("2 4 0", true, 1, 0), ("2 6 false", false, 0, 1), ("2 6 true", true, 1, 1), ("2 4 1", false, 1, 1)],
    ] {
        let Some(mut s) = start_with("meb1", |o| o.filter_tag = true) else { return };
        s.b.ee.borrow_mut().poke(0x81, 1);
        s.b.ee.borrow_mut().poke(0x160, 1);
        s.establish();
        s.set(2, 1, "true");
        s.run(4000);
        for (i, (write, on, plain, asleep)) in steps.iter().enumerate() {
            s.ask(&format!("down set_properties {write}"));
            s.run(500);
            let (plasma, uv) = (s.b.mcu.sys.p.f4.level(2, 11), s.b.mcu.sys.p.f4.level(1, 3));
            assert_eq!((plasma, uv), (*on, true), "step {i}, {write}");
            s.property(2, 6, if *on { "true" } else { "false" });
            assert_eq!((s.saved(0x81), s.saved(0x160)), (*plain, *asleep), "stored after step {i}, {write}");
        }
    }
}

#[test]
fn meb1_powers_its_sensor_and_motor() {
    powers_its_sensor_and_motor("meb1");
}
#[test]
fn meb1_stops_charging_at_an_open_door() {
    stops_charging_at_an_open_door("meb1");
}
#[test]
fn mb5a_stops_charging_at_an_open_door() {
    stops_charging_at_an_open_door("mb5a");
}
#[test]
fn mb5a_describes_its_filter() {
    four_describes_its_filter("mb5a");
}
#[test]
fn mb5a_keeps_an_unknown_favorite_word() {
    four_keeps_an_unknown_favorite_word("mb5a");
}
#[test]
fn mb5a_answers_the_rest_of_the_specification() {
    four_answers_the_rest_of_the_specification("mb5a");
}
#[test]
fn mb5a_resets_the_network_of_an_original_host() {
    four_resets_the_network_of_an_original_host("mb5a");
}
#[test]
fn mb5a_runs_at_a_favorite_speed() {
    four_runs_at_a_favorite_speed("mb5a");
}
#[test]
fn mb5a_top_favorite_needs_a_tag() {
    top_favorite_needs_a_tag("mb5a");
}
#[test]
fn mb5_stops_charging_at_an_open_door() {
    stops_charging_at_an_open_door("mb5");
}
#[test]
fn vb4_stops_charging_at_an_open_door() {
    stops_charging_at_an_open_door("vb4");
}
#[test]
fn za1_powers_its_sensor() {
    powers_its_sensor_and_motor("za1");
}
#[test]
fn mb5_describes_its_filter() {
    four_describes_its_filter("mb5");
}
#[test]
fn mb5_keeps_an_unknown_favorite_word() {
    four_keeps_an_unknown_favorite_word("mb5");
}
#[test]
fn mb5_answers_the_rest_of_the_specification() {
    four_answers_the_rest_of_the_specification("mb5");
}
#[test]
fn mb5_resets_the_network_of_an_original_host() {
    four_resets_the_network_of_an_original_host("mb5");
}
#[test]
fn mb5_runs_at_a_favorite_speed() {
    four_runs_at_a_favorite_speed("mb5");
}
#[test]
fn mb5_top_favorite_needs_a_tag() {
    top_favorite_needs_a_tag("mb5");
}
#[test]
fn vb4_describes_its_filter() {
    four_describes_its_filter("vb4");
}
#[test]
fn vb4_keeps_an_unknown_favorite_word() {
    four_keeps_an_unknown_favorite_word("vb4");
}
#[test]
fn vb4_answers_the_rest_of_the_specification() {
    four_answers_the_rest_of_the_specification("vb4");
}
#[test]
fn vb4_resets_the_network_of_an_original_host() {
    four_resets_the_network_of_an_original_host("vb4");
}
#[test]
fn vb4_runs_at_a_favorite_speed() {
    four_runs_at_a_favorite_speed("vb4");
}
#[test]
fn vb4_top_favorite_needs_a_tag() {
    top_favorite_needs_a_tag("vb4");
}
