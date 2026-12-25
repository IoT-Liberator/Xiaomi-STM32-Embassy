//! One list of functions for all five models: the table in docs/FUNCTIONS.md.
//! `cargo xtask sim --board X` tries every row on the packed file of X. A
//! function the table promises must work. One it leaves out must have a reason
//! there, and must really be missing, so that neither side falls behind.

mod common;
mod image;

use common::Sim;
use cortexsim_purifier::board::AfterReset;
use cortexsim_purifier::miio::{MiioHost, tokens};
use cortexsim_purifier::product::{Product, ProductBoard, ProductOptions};

const TABLE: &str = include_str!("../../../docs/FUNCTIONS.md");
const MODELS: [&str; 5] = ["mb3", "meb1", "mb5", "vb4", "za1"];
/// The 4 with an STM32 has the column of the 4.
const TWIN: &str = "mb5a";

enum Board {
    ThreeH(Box<Sim>),
    Other(Box<ProductBoard>),
}
use Board::*;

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

/// Where a model keeps the common properties.
struct Ids {
    power: (u32, u32),
    mode: (u32, u32),
    pm25: (u32, u32),
    temperature: (u32, u32),
    humidity: (u32, u32),
    rpm: (u32, u32),
    life: (u32, u32),
    hours: (u32, u32),
    lock: (u32, u32),
    sound: (u32, u32),
    light: (u32, u32),
    favorite: (u32, u32),
}

struct Unit {
    id: &'static str,
    board: Board,
}

#[derive(Default)]
struct Setup {
    /// Header of the particle sensor's frames, 0x44 by default.
    sensor: Option<u8>,
    noisy_storage: bool,
}

impl Unit {
    /// A board with everything fitted, which the host has probed.
    fn new(id: &'static str, setup: Setup) -> Option<Self> {
        let mut u = Self::silent(id, setup)?;
        u.run(3500);
        assert_eq!(u.get(91, 1), "1");
        Some(u)
    }

    fn silent(id: &'static str, setup: Setup) -> Option<Self> {
        let board = if id == "mb3" {
            ThreeH(Box::new(common::prepare_with(|o| {
                (o.filter_tag, o.after_reset) = (true, AfterReset::Halt);
            })?))
        } else {
            let o = ProductOptions {
                filter_tag: true,
                pms_control: true,
                after_reset: AfterReset::Halt,
                ..Default::default()
            };
            Other(Box::new(image::board(Product::by_id(id).unwrap(), o)?))
        };
        let mut u = Unit { id, board };
        both!(u, b => {
            let mut p = b.pms.borrow_mut();
            (p.header, p.pm1, p.pm25, p.pm10, p.words[0]) = (setup.sensor.unwrap_or(0x44), 7, 60, 91, 640);
            b.ee.borrow_mut().noisy = setup.noisy_storage;
        });
        Some(u)
    }

    fn run(&mut self, ms: u64) {
        match &mut self.board {
            ThreeH(s) => s.run_ms(ms),
            Other(b) => {
                b.run_ms(ms);
                let e = b.mcu.sys.strict.errors.borrow();
                assert!(e.is_empty(), "unmapped/unmodelled: {:?}", &e[..e.len().min(4)]);
            }
        }
    }
    fn host(&mut self) -> &mut MiioHost {
        both!(self, b => &mut b.host)
    }
    /// The answer to a request, or nothing within two seconds.
    fn ask(&mut self, line: &str) -> Option<Vec<String>> {
        let n = self.host().results.len();
        self.host().queue.push_back(line.into());
        for _ in 0..100 {
            self.run(20);
            if let Some(r) = self.host().results.get(n) {
                return Some(tokens(&r.1.split(' ').skip(1).collect::<Vec<_>>()));
            }
        }
        None
    }
    /// The value, or the code if it is not 0.
    fn get(&mut self, siid: u32, piid: u32) -> String {
        let t = self.ask(&format!("down get_properties {siid} {piid}")).expect("no answer");
        if t[2] == "0" { t[3].clone() } else { t[2].clone() }
    }
    fn number(&mut self, id: (u32, u32)) -> Option<f64> {
        self.get(id.0, id.1).parse().ok().filter(|v| *v >= 0.0)
    }
    fn set(&mut self, siid: u32, piid: u32, value: &str) -> bool {
        self.ask(&format!("down set_properties {siid} {piid} {value}")).expect("no answer")[2] == "0"
    }
    /// A setting that takes the value and gives it back.
    fn keeps(&mut self, id: (u32, u32), value: &str) -> bool {
        self.set(id.0, id.1, value) && self.get(id.0, id.1) == value
    }
    fn on(&mut self) {
        let p = self.ids().power;
        assert!(self.keeps(p, "true"), "{} does not switch on", self.id);
        self.run(5000);
    }
    fn frame(&mut self) -> Vec<u8> {
        match &mut self.board {
            ThreeH(s) => s.b.oled.borrow().ram_frame(96),
            Other(b) => b.display.frame(),
        }
    }
    /// Whether the display ever shows something else than now within `ms`.
    fn picture_changes(&mut self, ms: u64) -> bool {
        let before = self.frame();
        (0..ms / 100).any(|_| {
            self.run(100);
            self.frame() != before
        })
    }
    /// The pin is high.
    fn level(&mut self, pin: (u8, u8)) -> bool {
        both!(self, b => b.mcu.sys.p.f4.level(pin.0, pin.1))
    }
    /// Full brightness and none, as this model counts.
    fn brightness(&self) -> [&'static str; 2] {
        if matches!(self.id, "mb3" | "za1") { ["0", "2"] } else { ["2", "0"] }
    }
    /// Duty of the channels that show the air.
    fn air_light(&self) -> Vec<f64> {
        match &self.board {
            ThreeH(s) => s.b.leds.iter().map(|l| l.borrow().duty()).collect(),
            Other(b) => b.indicators.iter().take(3).map(|l| l.borrow().duty()).collect(),
        }
    }
    /// Duty of the keys' light, where the board has one.
    fn key_light(&self) -> Option<f64> {
        match &self.board {
            ThreeH(_) => None,
            Other(b) => b.indicators.get(3).map(|l| l.borrow().duty()),
        }
    }
    /// The I2C buses, the one of the settings memory first.
    fn buses(&self) -> &'static [usize] {
        match self.id {
            "mb3" | "meb1" => &[1, 3],
            "mb5" | "mb5a" => &[1],
            "vb4" => &[2],
            _ => &[1, 2],
        }
    }
    /// The next transfer finds the fault: a changed setting for the memory, on the 3H the
    /// touch key for the other bus. The climate sensor is read all the time.
    fn use_buses(&mut self) {
        let sound = self.ids().sound;
        let value = if self.get(sound.0, sound.1) == "true" { "false" } else { "true" };
        self.set(sound.0, sound.1, value);
        for on in [true, false] {
            if let ThreeH(s) = &mut self.board {
                s.touch(on);
            }
            self.run(200);
        }
    }
    fn blocked(&mut self, bus: usize) -> bool {
        let f = both!(self, b => b.mcu.sys.p.f4.i2c_faults.get())[bus];
        f.stuck || f.held > 0
    }
    fn door(&mut self, open: bool) {
        match &mut self.board {
            ThreeH(s) => s.b.set_door(open),
            Other(b) => b.set_guard(open),
        }
    }
    /// The power key, or the button of the 3H, goes down or up.
    fn key(&mut self, down: bool) {
        match &mut self.board {
            ThreeH(s) => s.b.set_button(down),
            Other(b) if b.touch.is_some() => b.set_touch(u8::from(down)),
            Other(b) => b.set_key(0, down),
        }
    }
    /// Hold the pair of keys that resets, for `ms`. The lines sent since.
    fn hold_pair(&mut self, ms: u64) -> Vec<String> {
        let from = self.host().lines.len();
        for down in [true, false] {
            match &mut self.board {
                ThreeH(s) => {
                    s.b.set_touch(down);
                    s.b.set_button(down);
                }
                Other(b) if b.touch.is_some() => b.set_touch(if down { 6 } else { 0 }),
                Other(b) => {
                    b.set_key(0, down);
                    b.set_key(1, down);
                }
            }
            self.run(if down { ms } else { 1500 });
        }
        self.host().lines[from..].iter().map(|l| l.1.clone()).collect()
    }
    /// Press it for 200 ms: whether that gives a sound.
    fn press_sounds(&mut self) -> bool {
        self.key(true);
        let down = self.sounds(200);
        self.key(false);
        self.sounds(500) || down
    }
    /// An output that charges the air: with the unit and its setting, and with
    /// nothing else.
    fn follows(id: &'static str, pin: (u8, u8), setting: (u32, u32)) -> Option<bool> {
        let mut u = Self::silent(id, Setup::default())?;
        for _ in 0..700 {
            u.run(5);
            assert!(!u.level(pin), "on during the start");
        }
        if !u.keeps(setting, "false") {
            return Some(false);
        }
        u.on();
        assert!(!u.level(pin), "on although switched off");
        u.run(3000);
        // Started with the unit on and the setting off: never a pulse.
        let stored = both!(u, b => b.ee.borrow().memory.clone());
        let mut again = Self::silent(id, Setup::default())?;
        both!(again, b => b.ee.borrow_mut().memory = stored);
        for _ in 0..2000 {
            again.run(5);
            assert!(!again.level(pin), "a pulse although stored as off");
        }
        let power = again.ids().power;
        assert_eq!(again.get(power.0, power.1), "true", "the settings were not read");
        // On and off with the setting.
        let works = u.keeps(setting, "true") && {
            u.run(100);
            u.level(pin)
        };
        // An open door wins at once, and closing it switches nothing on.
        u.door(true);
        u.run(1);
        assert!(!u.level(pin), "on behind an open door");
        for _ in 0..400 {
            u.run(5);
            assert!(!u.level(pin), "on behind an open door");
        }
        u.door(false);
        u.run(3000);
        assert!(!u.level(pin), "on after the door was closed");
        u.on();
        assert!(u.level(pin));
        // A motor that does not turn stops them, too.
        both!(u, b => b.fan.borrow_mut().stalled = true);
        u.run(50_000);
        assert!(!u.level(pin), "on with a stopped fan");
        both!(u, b => b.fan.borrow_mut().stalled = false);
        u.set(power.0, power.1, "false");
        u.on();
        assert!(u.level(pin));
        u.set(power.0, power.1, "false");
        u.run(100);
        assert!(!u.level(pin), "on with the unit off");
        u.on();
        u.host().queue.push_back("down update_fw".into());
        u.run(300);
        assert!(!u.level(pin), "on during an update");
        Some(works)
    }
    /// Whether the buzzer sounds within `ms`.
    fn sounds(&mut self, ms: u64) -> bool {
        (0..ms / 20).any(|_| {
            self.run(20);
            both!(self, b => b.buzzer.borrow().toggling())
        })
    }
    fn resets(&mut self) -> usize {
        both!(self, b => b.reset_log.len())
    }

    /// No coarse particles, on the boards that count them.
    fn quiet_coarse(&mut self) {
        both!(self, b => b.pms.borrow_mut().words[0] = 1);
    }
    /// PM2.5 and speeds of the curve's anchors, in the unit of the board.
    fn anchors(&self) -> ([i32; 6], [i32; 6]) {
        let four = [0, 20, 35, 55, 100, 150];
        match self.id {
            "mb3" => ([0, 35, 75, 115, 150, 250], [97, 192, 325, 400, 475, 537]),
            "meb1" => (four, [470, 900, 1150, 1250, 1400, 1700]),
            "mb5" | "mb5a" => (four, [450, 900, 1050, 1250, 1500, 2000]),
            "vb4" => (four, [490, 860, 900, 1050, 1360, 1650]),
            _ => ([0, 20, 35, 40, 55, 150], [420, 640, 1250, 1410, 1700, 2150]),
        }
    }
    /// The speed that drives the motor, in that unit.
    fn demand(&mut self) -> i32 {
        both!(self, b => {
            let hz = f64::from(b.fan.borrow().clock_hz());
            if self.id == "mb3" { hz as i32 } else { (hz * 4.0).round() as i32 }
        })
    }
    /// Whether the motor gets this speed. The simulator tells whole Hz.
    fn runs_at(&mut self, speed: i32) -> bool {
        let unit = if self.id == "mb3" { 1 } else { 4 };
        self.demand().abs_diff(speed) <= unit
    }
    /// The fields of 91:30.
    fn curve(&mut self) -> Vec<Option<i32>> {
        self.get(91, 30).trim_matches('"').split(',').map(|v| v.parse().ok()).collect()
    }

    fn ids(&self) -> Ids {
        match self.id {
            "mb3" => Ids { power: (2, 2), mode: (2, 5), pm25: (3, 6), temperature: (3, 8), humidity: (3, 7), rpm: (10, 8), life: (4, 3), hours: (4, 5), lock: (7, 1), sound: (5, 1), light: (6, 1), favorite: (10, 10) },
            "za1" => Ids { power: (2, 1), mode: (2, 5), pm25: (3, 6), temperature: (3, 8), humidity: (3, 7), rpm: (10, 11), life: (4, 3), hours: (4, 5), lock: (7, 1), sound: (5, 1), light: (6, 1), favorite: (10, 10) },
            id => Ids { power: (2, 1), mode: (2, 4), pm25: (3, 4), temperature: (3, 7), humidity: (3, 1), rpm: (9, 1), life: (4, 1), hours: (4, 3), lock: (8, 1), sound: (6, 1), light: (13, 2), favorite: if id == "meb1" { (14, 1) } else { (9, 5) } },
        }
    }
}

/// Use of the filter on its tag, whichever way the board holds its reader.
trait Tagged {
    fn seconds(&self) -> u32;
}
impl Tagged for std::rc::Rc<std::cell::RefCell<cortexsim_purifier::devices::Clrc663>> {
    fn seconds(&self) -> u32 {
        self.borrow().tag.as_ref().map_or(0, |t| u32::from_le_bytes(t.pages[8]))
    }
}
impl<T: Tagged> Tagged for Option<T> {
    fn seconds(&self) -> u32 {
        self.as_ref().map_or(0, Tagged::seconds)
    }
}
fn tag_use(reader: &impl Tagged) -> u32 {
    reader.seconds()
}

type Check = fn(&'static str) -> Option<bool>;

/// A row of the table and what tries it. None: not the board of this run.
const CHECKS: &[(&str, Check)] = &[
    ("Settings: power, mode, favorite, lock, sound, brightness", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        let i = u.ids();
        Some(u.keeps(i.mode, "1") && u.keeps(i.mode, "2") && u.keeps(i.favorite, "5") && u.keeps(i.lock, "true") && u.keeps(i.lock, "false") && u.keeps(i.sound, "false") && u.keeps(i.light, "1") && u.keeps(i.power, "false"))
    }),
    ("PM2.5, temperature, humidity", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        let i = u.ids();
        Some(u.number(i.pm25) == Some(60.0) && u.number(i.temperature).is_some() && u.number(i.humidity).is_some())
    }),
    ("Motor speed", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        let rpm = u.ids().rpm;
        Some(u.number(rpm).is_some_and(|v| v > 200.0))
    }),
    ("Filter life and hours", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        let i = u.ids();
        Some(u.number(i.life).is_some() && u.number(i.hours).is_some())
    }),
    ("Used filter hours, set and reset by the host", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        let hours = u.ids().hours;
        let set = if matches!(id, "mb3" | "za1") { (9, 2) } else { (10, 1) };
        for h in [100u32, 0] {
            if !u.set(set.0, set.1, &h.to_string()) {
                return Some(false);
            }
            u.run(4000);
            if u.number(hours) != Some(f64::from(h)) {
                return Some(false);
            }
            // It is on the tag, in seconds, and the seconds since may be too.
            let tag = both!(u, b => tag_use(&b.rfid));
            assert!(tag >= h * 3600 && tag < h * 3600 + 60, "{h} h: the tag has {tag} s");
        }
        Some(true)
    }),
    ("Cleaned air and mean PM2.5", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        let [air, mean] = if matches!(id, "mb3" | "za1") { [(13, 1), (13, 2)] } else { [(11, 1), (11, 2)] };
        let before = u.get(air.0, air.1);
        u.run(310_000);
        let after = u.get(air.0, air.1);
        let ran = after.parse::<i64>().is_ok_and(|a| a > before.parse::<i64>().unwrap_or(-1));
        u.run(300_000);
        let mean = u.number(mean);
        // The simulated memory starts empty, at -1: the first sample is lost.
        Some(ran && mean.is_some_and(|m| (59.0..=120.0).contains(&m)))
    }),
    ("Model line on request, in every state", |id| {
        // Before the start sequence is through, running, off, after a fault.
        let mut u = Unit::silent(id, Setup::default())?;
        let family = if matches!(id, "mb3" | "za1") { "airpurifier" } else { "airp" };
        let model = format!("zhimi.{family}.{id}");
        let answers = |u: &mut Unit| {
            let line = format!("model {model}");
            let n = u.host().lines_since(&line, 0).len();
            u.host().queue.push_back("down MIIO_model_req".into());
            (0..100).any(|_| {
                u.run(20);
                u.host().lines_since(&line, 0).len() > n
            })
        };
        let mut all = answers(&mut u);
        u.run(3500);
        u.on();
        all &= answers(&mut u);
        let power = u.ids().power;
        u.set(power.0, power.1, "false");
        all &= answers(&mut u);
        u.on();
        both!(u, b => b.fan.borrow_mut().stalled = true);
        u.run(48_000);
        assert_ne!(u.get(91, 3).parse::<u32>().unwrap() & 3, 0, "no motor fault");
        Some(all && answers(&mut u))
    }),
    ("`91:2` capabilities", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        Some(u.get(91, 2).parse::<u32>().is_ok_and(|v| v & 97 == 97))
    }),
    ("`91:3` sensor fault, raised and cleared", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        let bit = |u: &mut Unit| u.get(91, 3).parse::<u32>().unwrap() & 4;
        assert_eq!(bit(&mut u), 0);
        both!(u, b => b.pms.borrow_mut().enabled = false);
        u.run(20_000);
        let raised = bit(&mut u) == 4;
        both!(u, b => b.pms.borrow_mut().enabled = true);
        u.run(3000);
        Some(raised && bit(&mut u) == 0)
    }),
    ("`91:3` storage fault", |id| {
        let mut u = Unit::new(id, Setup { noisy_storage: true, ..Default::default() })?;
        u.run(8000);
        Some(u.get(91, 3).parse::<u32>().unwrap() & 32 != 0)
    }),
    ("`91:4` running program", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        let v = u.get(91, 4);
        Some(v.trim_matches('"').split_once(',').is_some_and(|(len, crc)| len.parse::<u32>().is_ok() && crc.len() == 8))
    }),
    ("`91:5` version and build", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        Some(common::is_version(&u.get(91, 5)))
    }),
    ("`91:6` controller ID", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        Some(u.get(91, 6).len() == 26)
    }),
    ("`91:7` cause of the last start", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        Some(u.get(91, 7).starts_with("\"0,"))
    }),
    ("`91:7` where the last run stopped", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        let v = u.get(91, 7);
        Some(v.starts_with('"') && !v.contains('-'))
    }),
    ("`91:10`, `91:11` PM1.0 and PM10", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        Some((u.get(91, 10), u.get(91, 11)) == ("7".into(), "91".into()))
    }),
    ("`91:12` fan of the particle sensor", |id| {
        let mut u = Unit::new(id, Setup { sensor: Some(0x42), ..Default::default() })?;
        u.on();
        Some(u.get(91, 12) == "640")
    }),
    ("`91:13` serial number of the particle sensor", |id| {
        let mut u = Unit::new(id, Setup { sensor: Some(0x43), ..Default::default() })?;
        u.on();
        Some(u.get(91, 13) == "\"00000001000200030004\"")
    }),
    ("`91:14` kind of particle sensor", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        Some(u.get(91, 14) == "\"H44\"")
    }),
    ("`91:20` pairing code on the display", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.run(3000);
        Some(u.set(91, 20, "\"60,00000000000,TEST\"") && u.picture_changes(2000))
    }),
    ("`91:20` time left of a pairing window", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        Some(u.set(91, 20, "\"60\"") && u.picture_changes(2000))
    }),
    ("`91:21` identify on the display", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.run(3000);
        Some(u.set(91, 21, "3") && u.picture_changes(2000))
    }),
    ("`91:21` identify with a sound", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.run(3000);
        assert!(!u.sounds(500), "a sound without a cause");
        Some(u.set(91, 21, "3") && u.sounds(500))
    }),
    ("`91:30` curve state", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        Some(u.get(91, 30).split(',').count() == 16)
    }),
    ("Auto and Sleep as the original until a curve is written", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.quiet_coarse();
        u.on();
        u.run(35_000);
        let (_, y) = u.anchors();
        let field = u.curve();
        // The mean is there, the curve is not in use, and Auto keeps its step.
        assert_eq!((field[4], field[13]), (Some(0), Some(600)));
        let mut step = u.anchors().0.iter().rposition(|x| *x < 60).unwrap();
        if id.starts_with("mb5") {
            // So near to a limit it ends its way up one step early.
            step -= 1;
        }
        Some(field[14] == Some(0) && u.runs_at(y[step]) && {
            let mode = u.ids().mode;
            u.set(mode.0, mode.1, "1");
            u.run(1000);
            u.runs_at(y[0])
        })
    }),
    ("`91:31` curve with its gamma", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.quiet_coarse();
        u.on();
        if !u.set(91, 31, "\"0,1,150,0,5\"") || !u.set(91, 31, "\"1,2,100,0,1\"") {
            return Some(false);
        }
        u.run(50_000);
        let (x, y) = u.anchors();
        let i = x.iter().rposition(|x| *x < 60).unwrap();
        let t = f64::from(60 - x[i]) / f64::from(x[i + 1] - x[i]);
        let want = f64::from(y[i]) + f64::from(y[i + 1] - y[i]) * t.powf(1.5);
        let field = u.curve();
        assert_eq!((field[4], field[5], field[6], field[9]), (Some(1), Some(1), Some(150), Some(2)));
        let near = |a: i32, b: f64| (f64::from(a) - b).abs() <= 4.0 + b / 100.0;
        let auto = near(field[14].unwrap(), want) && field[15] == field[14] && near(u.demand(), want);
        // Sleep is capped at the second anchor. The switch keeps the generation.
        let generation = field[2].unwrap();
        let switched = u.set(91, 32, &format!("\"1,{generation},1,2,0\""));
        u.run(50_000);
        Some(auto && switched && u.curve()[2] == Some(generation) && near(u.demand(), f64::from(y[1])))
    }),
    ("Coarse particles hold the curve up", |id| {
        // The simulated index of 100 is in the highest band, PM2.5 of 60 is not.
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        assert!(u.set(91, 31, "\"0,1,100,0,5\""));
        u.run(50_000);
        let (_, y) = u.anchors();
        Some(u.runs_at(y[5]))
    }),
    ("`91:33` settings on a condition", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        let power = u.ids().power;
        let done = (0..8).any(|gen_| u.set(91, 33, &format!("\"{gen_},1,1\"")));
        Some(done && u.get(power.0, power.1) == "true" && !u.set(91, 33, "\"999,0,-\""))
    }),
    ("Ionizer, on Elite its plasma stage", |id| {
        Unit::follows(id, if id == "meb1" { (2, 11) } else { (2, 13) }, (2, 6))
    }),
    ("UV lamp", |id| Unit::follows(id, (1, 3), (2, 7))),
    ("Light for the air quality", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        let light = u.ids().light;
        let bright = u.brightness()[0];
        assert!(u.keeps(light, bright));
        u.quiet_coarse();
        both!(u, b => b.pms.borrow_mut().pm25 = 200);
        u.on();
        u.run(8000);
        let bad = u.air_light();
        both!(u, b => b.pms.borrow_mut().pm25 = 5);
        u.run(8000);
        let good = u.air_light();
        let power = u.ids().power;
        u.set(power.0, power.1, "false");
        u.run(500);
        let off = u.air_light();
        Some(bad != good && [&bad, &good].iter().all(|d| d.iter().any(|d| *d > 0.0)) && off.iter().all(|d| *d == 0.0))
    }),
    ("Light behind the keys", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        Some(u.key_light().is_some_and(|on| {
            let light = u.ids().light;
            let dark = u.brightness()[1];
            u.keeps(light, dark) && {
                u.run(500);
                u.key_light().is_some_and(|dark| dark > 0.0 && dark < on)
            }
        }))
    }),
    ("Sound for a key", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.run(3000);
        let on = u.press_sounds();
        u.run(3000);
        let sound = u.ids().sound;
        assert!(u.keeps(sound, "false"));
        u.run(3000);
        Some(on && !u.press_sounds())
    }),
    ("A change at a key reported to the host", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.run(3000);
        // The key switches the unit on, on the 3H it dims the display.
        let (s, p) = if id == "mb3" { (6, 1) } else { u.ids().power };
        let from = u.host().lines.len();
        u.press_sounds();
        u.run(2000);
        let report = format!(" {s} {p} {}", u.get(s, p));
        let lines = &u.host().lines[from..];
        Some(lines.iter().any(|l| l.1.starts_with("properties_changed") && format!("{} ", l.1).contains(&format!("{report} "))))
    }),
    ("Two keys held: pairing with our companion, factory reset at 15 s", |id| {
        let sent = |lines: &[String], line: &str| lines.iter().any(|l| l == line);
        let mut u = Unit::new(id, Setup::default())?;
        let sound = u.ids().sound;
        assert!(u.keeps(sound, "false"));
        // The Elite's original wants ten seconds, the others less than seven.
        let short = if id == "meb1" { 10_500 } else { 8000 };
        for ms in [8000, short] {
            let lines = u.hold_pair(ms);
            assert!(!sent(&lines, "restore"), "restore after {ms} ms");
            assert_eq!(sent(&lines, "event_occured 91 1"), ms == short, "{ms} ms: {lines:?}");
        }
        assert_eq!(u.get(sound.0, sound.1), "false");
        u.run(3000);
        let lines = u.hold_pair(15_500);
        let reset = sent(&lines, "restore") && u.get(sound.0, sound.1) == "true";
        // A companion that has just started may be ours.
        let mut unknown = Unit::silent(id, Setup::default())?;
        unknown.run(5000);
        let lines = unknown.hold_pair(short);
        assert!(!sent(&lines, "restore"), "restore to an unknown companion");
        // An original one gets it as from the original firmware.
        let mut plain = Unit::silent(id, Setup::default())?;
        plain.run(36_000);
        let lines = plain.hold_pair(short);
        Some(reset && sent(&lines, "restore"))
    }),
    ("Update of the controller at the request of the host", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.host().queue.push_back("down update_fw".into());
        // The Elite asks for the file first, which this host does not have.
        u.run(if id == "meb1" { 8000 } else { 3000 });
        Some(u.resets() > 0)
    }),
    ("Free a blocked sensor bus, running and at the start", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.on();
        let (temperature, sound) = (u.ids().temperature, u.ids().sound);
        // A device that holds the line, and a controller that never sees the bus free.
        for bus in u.buses() {
            for clocks in [1, 5, 9, 0] {
                both!(u, b => if clocks == 0 { b.mcu.sys.p.f4.i2c_stick(*bus) } else { b.mcu.sys.p.f4.i2c_hold(&b.mcu.sys, *bus, clocks) });
                u.use_buses();
                u.run(7000);
                if u.blocked(*bus) || u.number(temperature).is_none() {
                    return Some(false);
                }
            }
        }
        // Settings are written again.
        assert!(u.keeps(sound, "true"));
        u.run(3000);
        let writes = both!(u, b => b.ee.borrow().data_writes);
        assert!(u.keeps(sound, "false"));
        u.run(3000);
        let written = both!(u, b => b.ee.borrow().data_writes) > writes;
        // The next start finds the line held, and the settings all the same.
        let stored = both!(u, b => b.ee.borrow().memory.clone());
        let mut again = Unit::silent(id, Setup::default())?;
        let bus = again.buses()[0];
        both!(again, b => {
            b.ee.borrow_mut().memory = stored;
            b.mcu.sys.p.f4.i2c_hold(&b.mcu.sys, bus, 6);
        });
        again.run(12_000);
        let power = again.ids().power;
        Some(written && again.get(power.0, power.1) == "true" && again.get(sound.0, sound.1) == "false" && again.number(temperature).is_some())
    }),
    ("Start again after a hang", |id| {
        let mut u = Unit::new(id, Setup::default())?;
        u.run(7000);
        both!(u, b => {
            // An endless loop in RAM that nothing uses.
            use cortexsim_core::cpu::Memory;
            let at = if matches!(id, "mb3" | "meb1" | "mb5a") { 0x2001_0000 } else { 0x2000_4000 };
            b.mcu.mem.write32(at, 0xE7FE_E7FE);
            b.mcu.cpu.regs.r[15] = at;
        });
        match &mut u.board {
            ThreeH(s) => drop(s.b.run_ms(8000)),
            Other(b) => drop(b.run_ms(8000)),
        }
        Some(u.resets() > 0)
    }),
];

/// The rows of the table: function, and its cell for each model.
fn rows() -> Vec<(String, Vec<String>)> {
    let mut rows: Vec<_> = TABLE
        .lines()
        .filter(|l| l.starts_with('|'))
        .map(|l| {
            let mut cells = l.trim_matches('|').split('|').map(|c| c.trim().to_owned());
            (cells.next().unwrap(), cells.collect::<Vec<_>>())
        })
        .collect();
    let head = rows.remove(0);
    assert_eq!(head.1, ["3H", "Elite", "4", "4 Pro", "Smartmi"]);
    rows.remove(0);
    rows
}

/// The table and the list above name the same functions, and every gap has a
/// reason below the table.
#[test]
fn the_table_is_complete() {
    let rows = rows();
    let named: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    let tried: Vec<&str> = CHECKS.iter().map(|c| c.0).collect();
    assert_eq!(named, tried);
    for (function, cells) in &rows {
        assert_eq!(cells.len(), MODELS.len(), "{function}");
        for cell in cells.iter().filter(|c| *c != "yes") {
            assert!(cell.len() == 1 && TABLE.contains(&format!("\n- **{cell}** ")), "{function}: no reason {cell:?}");
        }
    }
}

#[test]
fn every_function_is_as_the_table_says() {
    let model = std::env::var("SIM_BOARD").unwrap_or_default();
    let Some(column) = MODELS.iter().position(|m| *m == model || (model == TWIN && *m == "mb5")) else {
        eprintln!("skipped: SIM_BOARD is not set");
        return;
    };
    // Independent boards: one thread each.
    let results: Vec<_> = std::thread::scope(|scope| {
        let running: Vec<_> = CHECKS.iter().map(|(name, check)| (name, scope.spawn(move || check(this_model().unwrap())))).collect();
        running.into_iter().map(|(name, t)| (*name, t.join())).collect()
    });
    let mut wrong = Vec::new();
    for ((name, result), (_, cells)) in results.into_iter().zip(rows()) {
        let promised = cells[column] == "yes";
        match result {
            Ok(Some(works)) if works == promised => {}
            Ok(works) => wrong.push(format!("{name}: the table says {:?}, tried: {works:?}", cells[column])),
            Err(_) => wrong.push(format!("{name}: failed, see above")),
        }
    }
    assert!(wrong.is_empty(), "{model}:\n{}", wrong.join("\n"));
}

/// The model of this run, if any.
fn this_model() -> Option<&'static str> {
    let model = std::env::var("SIM_BOARD").unwrap_or_default();
    MODELS.into_iter().chain([TWIN]).find(|m| *m == model)
}

/// A device that never lets go: the unit starts, says what is wrong, runs on, and leaves
/// the stored settings alone, also when the line comes back.
#[test]
fn a_line_held_for_good_costs_the_sensors_and_not_the_settings() {
    let Some(id) = this_model() else { return };
    let Some(mut u) = Unit::new(id, Setup::default()) else { return };
    u.on();
    let (power, sound, temperature) = (u.ids().power, u.ids().sound, u.ids().temperature);
    assert!(u.keeps(sound, "false"));
    u.run(3000);
    let stored = both!(u, b => b.ee.borrow().memory.clone());
    let mut u = Unit::silent(id, Setup::default()).unwrap();
    let bus = u.buses()[0];
    both!(u, b => {
        b.ee.borrow_mut().memory = stored.clone();
        b.mcu.sys.p.f4.i2c_hold(&b.mcu.sys, bus, u32::MAX);
    });
    u.run(15_000);
    assert_eq!(u.get(91, 1), "1", "the host has an answer");
    assert_eq!(u.resets(), 0);
    let faults: u32 = u.get(91, 3).parse().unwrap();
    assert_eq!(faults & 32, 32, "settings memory");
    if id == "mb3" || id.starts_with("mb5") || id == "vb4" {
        assert_eq!((faults & 8, u.number(temperature)), (8, None), "same bus");
    }
    // It can be used.
    u.set(power.0, power.1, "true");
    u.run(4000);
    assert_eq!(u.get(power.0, power.1), "true");
    u.set(sound.0, sound.1, "true");
    both!(u, b => b.mcu.sys.p.f4.i2c_hold(&b.mcu.sys, bus, 0));
    u.run(8000);
    assert!(u.number(temperature).is_some(), "the sensor is back");
    let now = both!(u, b => b.ee.borrow().memory.clone());
    assert!(now == stored, "the stored settings were overwritten");
}

/// The software may be late at any moment of a transfer: the end of a read does not depend
/// on its speed. The settings are read at the start, one short read after the other.
#[test]
fn no_delay_in_a_transfer_blocks_a_bus() {
    let Some(id) = this_model() else { return };
    let lost: Vec<String> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..6u64).map(|part| scope.spawn(move || {
            let mut u = Unit::silent(id, Setup::default())?;
            for step in 0..6000 {
                both!(u, b => {
                    let now = b.mcu.ns() + 300_000 + part * 11_000;
                    b.run_until_ns(now);
                    if !b.mcu.cpu.sleeping {
                        b.mcu.stand_still(true);
                        b.run_until_ns(now + 130_000);
                        b.mcu.stand_still(false);
                    }
                });
                for bus in u.buses() {
                    if u.blocked(*bus) {
                        return Some(format!("I2C{bus} blocked, part {part}, step {step}"));
                    }
                }
            }
            u.run(4000);
            // It was not blocked and freed again either: SDA was never pulled by hand.
            let by_hand = both!(u, b => {
                let faults = b.mcu.sys.p.f4.i2c_faults.get();
                let sda = |port, pin| faults.iter().any(|f| f.pins.is_some_and(|p| p.1 == (port, pin)));
                b.mcu.sys.p.f4.pin_events.borrow().iter().filter(|e| !e.level && sda(e.port, e.pin)).count()
            });
            if by_hand > 0 {
                return Some(format!("freed {by_hand} times, part {part}"));
            }
            let faults: u32 = u.get(91, 3).parse().unwrap();
            (faults & 32 != 0).then(|| format!("settings not read, part {part}"))
        })).collect();
        runs.into_iter().filter_map(|run| run.join().unwrap()).collect()
    });
    assert!(lost.is_empty(), "bus: {lost:?}");
}
