//! The start of the board and its first exchange with the host, its readings and settings, the
//! saved power, the way into an update, and what it tells about itself.

use firmware_scenarios::assembly::AfterReset;
use firmware_scenarios::assembly::Display;

use crate::harness::{crc32, image};
use crate::harness::{
    image::{transfer_with, transfer_with_manual_particles, transfer_with_tag},
    sim::{MiioLink, Sim},
};

impl Sim {
    /// An H44 frame, 20 PM2.5, 80 in the third
    /// word, the index in the fourth and a flag in the last.
    fn particles(&mut self, flag: u16, index: u16) {
        {
            let mut s = self.b.pms.borrow_mut();
            (s.pm25, s.pm10, s.words[0], s.words[9]) = (20, 80, index, flag);
        }
        self.b.send_particles();
    }
}

fn elf_with_manual_particles() -> Sim {
    image::transfer_elf(
        image::reference_board_id(),
        firmware_scenarios::assembly::ProductOptions {
            pms_period_ms: 0,
            pms_control: true,
            ..Default::default()
        },
    )
}

pub fn starts_answers_the_host_and_drives_its_fan() {
    let id = image::reference_board_id();
    check_startup_and_fan(transfer_with_manual_particles(id));
}

pub fn elf_starts_answers_the_host_and_drives_its_fan() {
    check_startup_and_fan(elf_with_manual_particles());
}

fn check_startup_and_fan(mut s: Sim) {
    let id = s.id;
    s.check_startup();
    s.establish();
    s.run(300);
    assert!(
        s.b.display.counts().0 >= 6144,
        "display bytes {:?}",
        s.b.display.counts()
    );
    if id == "meb1" {
        // DMA1 stream 4 targets SPI2's data register. This model exposes
        // the stream registers but has no per-length transfer counters.
        assert_eq!(s.reg(0x4002_6078), 0x4000_380c, "OLED DMA destination");
        assert_eq!(s.reg(0x4002_6004) & 0x0d, 0, "OLED DMA errors");
    } else {
        // DMA1 channel 5 (GD32 DMA0 channel 4) carries the entire 128×96
        // four-bit frame in a single transfer.
        let dma = &s.b.mcu.sys.p.f4.gd.dma_transfers;
        assert!(
            dma.borrow().contains_key(&(0, 4, 6144)),
            "missing full frame: {:?}",
            dma.borrow()
        );
        assert_eq!(s.reg(0x4002_0000) & 0x0888_8888, 0, "DMA errors");
    }
    if id == "za1" {
        assert_eq!(s.reg(0x4000_5804) & 63, 60);
        assert_eq!(s.reg(0x4000_581C), 300);
        assert_eq!(s.reg(0x4000_5820), 60);
        let Display::Ssd1320(d) = &s.b.display else {
            panic!("panel")
        };
        let prefix: String = d
            .borrow()
            .cmd_log
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        assert!(prefix.contains("FD12AE200021104F22005F"), "{prefix}");
        s.ask("down set_properties 2 1 true 2 5 1");
        s.property(2, 5, "1");
    } else {
        // On 4 and 4 Pro a manual level selects Manual, and 2:5 then names
        // the band of the speed. Elite keeps the two apart.
        s.ask("down set_properties 2 1 true 2 5 3 2 4 1");
        s.property(2, 4, "1");
        let four = s.is_4_or_4_pro();
        s.property(2, 5, if four { "1" } else { "3" });
        if four {
            s.property(9, 9, "3");
        }
    }
    s.run(550);
    let (psc, arr, ccr) = match id {
        "meb1" => (71, 8509, 4255),
        "mb5" => (71, 8927, 4463),
        "vb4" => (576, 1023, 511),
        _ => (960, 1189, 594),
    };
    let t = s.timer();
    let compare = if id == "vb4" { 0x3C } else { 0x38 };
    assert_eq!(
        (s.reg(t + 0x28), s.reg(t + 0x2C), s.reg(t + compare)),
        (psc, arr, ccr)
    );
    s.motor(true);
    assert_eq!(
        s.saved(crate::harness::profile::expected(id).power_bytes.start),
        1
    );
    let writes = s.b.ee.borrow().data_writes;
    assert_eq!(
        writes,
        match id {
            "meb1" => 3,
            "za1" => 2,
            _ => 5,
        },
        "EEPROM bytes written"
    );
    s.b.set_guard(true);
    s.run(20);
    s.motor(false);
    if s.is_4_or_4_pro() {
        s.wait_event(9, 3, 2000, 0).unwrap();
        s.property(9, 6, "true");
    }
    s.b.set_guard(false);
    if s.is_4_or_4_pro() {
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
        s.wait_event(9, 4, 2000, 0).unwrap();
        s.property(9, 6, "false");
        assert_eq!(s.b.host.events_since(9, 3, 0).len(), 1);
        s.b.set_lid(false);
    }
}

pub fn reads_its_sensors_and_keeps_its_settings() {
    let id = image::reference_board_id();
    check_sensors_and_settings(transfer_with_manual_particles(id));
}

pub fn elf_reads_its_sensors_and_keeps_its_settings() {
    check_sensors_and_settings(elf_with_manual_particles());
}

fn check_sensors_and_settings(mut s: Sim) {
    let id = s.id;
    s.establish();
    s.set(2, 1, "true");
    s.particles(0, 8);
    if id == "vb4" {
        s.run(30);
        s.particles(0, 39);
    }
    s.run(60);
    if id == "za1" {
        // Its climate and gas sensors are read a second after they were started.
        s.run(1000);
        s.particles(0, 8);
        s.run(60);
        s.property(3, 6, "20");
        s.property(3, 8, "21.5");
        let tvoc = s.get(3, 1);
        assert!(
            ["45", "49", "55"].contains(&tvoc.as_str()),
            "gas index {tvoc}"
        );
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
    } else if s.is_4_or_4_pro() {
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
        s.property(9, 4, if id == "vb4" { "1650" } else { "2000" });
        if id == "vb4" {
            s.property(15, 1, "11");
        }
    }
}

/// The second boot reads the actual bytes programmed by the first. A known
/// foreign marker must instead leave the settings memory untouched.
pub fn restores_its_settings_and_preserves_a_foreign_image() {
    let id = crate::harness::image::reference_board_id();
    let mut first = transfer_with_manual_particles(id);
    first.establish();
    let (siid, piid) = if id == "za1" { (6, 1) } else { (13, 2) };
    assert_eq!(first.set(2, 1, "true"), 0);
    assert_eq!(first.set(siid, piid, "1"), 0);
    first.run(1200);
    let mut restored = transfer_with_manual_particles(id);
    {
        let mut memory = restored.b.ee.borrow_mut();
        for address in 0..0x300 {
            memory.poke(address, first.saved(address));
        }
    }
    restored.establish();
    restored.property(2, 1, "true");
    restored.property(siid, piid, "1");
    assert_eq!(
        restored.b.ee.borrow().data_writes,
        0,
        "boot rewrote the image"
    );

    let mut foreign = transfer_with_manual_particles(id);
    for (offset, &byte) in b"smartmi_air_ma4\0".iter().enumerate() {
        foreign.b.ee.borrow_mut().poke(0x20 + offset, byte);
    }
    foreign.establish();
    assert_ne!(
        foreign.get(91, 3).parse::<u32>().unwrap() & 32,
        0,
        "missing storage fault"
    );
    foreign.property(2, 1, "false");
    assert_eq!(foreign.set(2, 1, "true"), 0);
    foreign.run(1000);
    assert_eq!(
        foreign.b.ee.borrow().data_writes,
        0,
        "foreign settings overwritten"
    );
}

pub fn starts_with_saved_power_and_stops_for_an_update() {
    let id = image::reference_board_id();
    check_update_with_saved_power(transfer_with_manual_particles(id));
}

pub fn elf_starts_with_saved_power_and_stops_for_an_update() {
    check_update_with_saved_power(elf_with_manual_particles());
}

fn check_update_with_saved_power(mut s: Sim) {
    let id = s.id;
    for (i, at) in crate::harness::profile::expected(id)
        .power_bytes
        .enumerate()
    {
        s.b.ee.borrow_mut().poke(at, u8::from(i == 0));
    }
    let before = s.word(0x0800_8000);
    s.establish();
    // The version on the wire and the one of service 91 are the same; with
    // SIM_VERSION, the one expected.
    let full = s.get(91, 5);
    let version = full
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"')?.split_once('+'))
        .filter(|v| v.1.len() == 8 && u32::from_str_radix(v.1, 16).is_ok())
        .unwrap_or_else(|| panic!("91:5 {full}"))
        .0
        .to_string();
    if let Ok(v) = std::env::var("SIM_VERSION") {
        assert_eq!(version, v);
    }
    let wire: String = version
        .split('.')
        .skip(1)
        .map(|p| format!("{:02}", p.parse::<u32>().unwrap().min(99)))
        .collect();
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
    assert_eq!(s.word(0x0800_8000), before);
    assert_eq!(s.b.host.lines_since("model", 0).len(), 1);
    let resets: &[&str] = if id == "meb1" { &[] } else { &["SYSRESETREQ"] };
    assert_eq!(s.resets(), resets);
}

/// Everything on the board at its own pace, 15 s.
/// The tach reaches the firmware as a speed, the sensor frames as PM2.5,
/// no bus transfer fails and the display gets no command it cannot take.
pub fn runs_with_every_device_live() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with(id, |_| {});
    s.b.pms.borrow_mut().pm25 = 35;
    s.establish();
    // A fixed mode exposes timer pauses independently of the Auto ramp.
    assert_eq!(s.set(2, if id == "za1" { 5 } else { 4 }, "2"), 0);
    exercise_all_devices(&mut s);
    let f = s.b.fan.borrow();
    assert!(
        f.run_episodes <= 2 && f.last_start_us < 3_000_000,
        "{} starts, the last at {} us",
        f.run_episodes,
        f.last_start_us
    );
}

/// Direct ELF startup with default mode and a free-running sensor.
pub fn elf_starts_in_auto_with_every_device_live() {
    let id = crate::harness::image::reference_board_id();
    let mut s = image::transfer_elf(id, Default::default());
    s.b.pms.borrow_mut().pm25 = 35;
    s.establish();
    exercise_all_devices(&mut s);
    s.property(2, if id == "za1" { 5 } else { 4 }, "0");
}

fn exercise_all_devices(s: &mut Sim) {
    let id = s.id;
    assert_eq!(s.set(2, 1, "true"), 0);
    s.run(15_000);
    s.motor(true);
    let f = s.b.fan.borrow();
    // Auto programs the timer once per ramp step. Bound every interruption,
    // including the ones before the final step.
    assert!(f.first_start_us.expect("fan never started") < 3_000_000);
    assert!(
        f.longest_pause_us <= 2,
        "fan timer paused for {} us",
        f.longest_pause_us
    );
    let nominal = f64::from(f.clock_hz()) * 4.0;
    assert!(
        (f.rpm() - nominal).abs() < 8.0,
        "{} rpm at {} Hz",
        f.rpm(),
        f.clock_hz()
    );
    drop(f);
    assert!(s.b.fan.borrow().fg_pulses > 500);
    assert!(s.b.pms.borrow().frames_sent >= 15);
    s.property(3, if id == "za1" { 6 } else { 4 }, "35");
    assert_eq!(
        s.get(91, 3).parse::<u32>().unwrap() & !(1 << 5),
        0,
        "faults"
    );
    let (_, unknown, ignored) = s.b.display.counts();
    assert_eq!((unknown, ignored), (0, 0), "display commands");
    assert!(s.b.display.on());
    assert!(s.b.display.frame().iter().any(|&p| p != 0), "a picture");
    assert!(s.b.reset_log.is_empty());
}

/// 91:4 is the program in the transfer file, 91:6 the controller's ID words.
pub fn describes_its_program() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_manual_particles(id);
    let file = image::file().expect("SIM_FILE is not set");
    let program = match id {
        "meb1" => &file[8..file.len() - 4],
        _ => &file[..file.len() - 6],
    };
    let crc = crc32(program);
    s.establish();
    s.property(91, 4, &format!("\"{},{crc:08x}\"", program.len()));
    let at = if id == "meb1" {
        0x1FFF_7A10
    } else {
        0x1FFF_F7E8
    };
    let uid: String = (0..3)
        .flat_map(|i| s.word(at + 4 * i).to_le_bytes())
        .map(|b| format!("{b:02x}"))
        .collect();
    s.property(91, 6, &format!("\"{uid}\""));
}

/// What the original also answers but never reports, save for the host's writes.
pub fn answers_band_country_timer_and_areas() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |o| o.after_reset = AfterReset::Boot);
    let page = |s: &Sim, v: [u8; 4]| {
        s.b.rfid
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tag
            .as_mut()
            .unwrap()
            .pages[5] = v
    };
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
    for (pm, band) in [
        (20, "0"),
        (30, "1"),
        (50, "2"),
        (90, "3"),
        (130, "4"),
        (200, "5"),
    ] {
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
        assert!(
            areas.starts_with("\"10~17,") && areas.ends_with(",35~60\""),
            "{areas}"
        );
        s.b.set_guard(true);
        s.run(500);
        page(&s, *b"0050");
        s.b.set_guard(false);
        s.run(2000);
        let areas = s.get(9, 12);
        assert!(
            areas.starts_with("\"7~13,") && areas.ends_with(",28~48\""),
            "{areas}"
        );
    } else {
        assert_eq!(areas, "-4001");
    }
    for read_only in ["9 8", "11 3"] {
        assert!(s
            .ask(&format!("down set_properties {read_only} 1"))
            .ends_with("-4003"));
    }
    // The country is saved, and read again at the next start.
    s.set(9, 10, "44");
    s.run(1500);
    s.property(9, 10, "44");
    let image: Vec<u8> = (0..0x800).map(|i| s.saved(i)).collect();
    assert_eq!(image[0x98..0x9C], [44, 0, 0, 0]);
    let mut s = transfer_with_tag(id, |o| o.eeprom = Some(image));
    s.establish();
    s.property(9, 10, "44");
}

/// Transfer images read settings before they poll the host. Queue Off at
/// reset, delay restore with a bad read and reboot from the resulting bytes.
pub fn the_first_host_command_follows_verified_restore() {
    let id = crate::harness::image::reference_board_id();
    let mut first = transfer_with_manual_particles(id);
    first.establish();
    assert_eq!(first.set(2, 1, "true"), 0);
    first.run(1200);
    let mut s = transfer_with_manual_particles(id);
    s.b.ee.borrow_mut().memory = first.b.ee.borrow().memory.clone();
    s.b.ee.borrow_mut().glitch_on_read = 2;
    s.b.host
        .queue
        .push_back("down set_properties 2 1 false".into());
    while s.b.ee.borrow().reads < 3 {
        assert!(s.now_ms() < 2000, "no settings read");
        s.run(1);
        assert!(s.b.host.sent.is_empty(), "host replied during restore");
    }
    s.run(4000);
    assert_eq!(
        s.b.host
            .results
            .first()
            .unwrap()
            .1
            .split_whitespace()
            .nth(3),
        Some("0")
    );
    s.property(2, 1, "false");
    assert!(s.b.ee.borrow().data_writes > 0, "no change from stored On");
    let mut again = transfer_with_manual_particles(id);
    again.b.ee.borrow_mut().memory = s.b.ee.borrow().memory.clone();
    again.establish();
    again.property(2, 1, "false");
    assert_eq!(again.b.fan.borrow().run_episodes, 0);
}
