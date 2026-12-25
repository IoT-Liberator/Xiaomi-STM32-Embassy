//! One of the five boards for the scenarios that are the same on all of them: `functions`,
//! `restart`, `sensor_bus` and `main_loop_timing`. The run's SIM_BOARD says which.

pub use super::miio::MiioLink;
use super::{endless_loop, four_boards, image, three_h};
use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::Stop;
use cortexsim_purifier::board::AfterReset;
use cortexsim_purifier::miio::MiioHost;
use cortexsim_purifier::product::ProductBoard;

pub enum Board {
    ThreeH(Box<three_h::Sim>),
    Other(Box<four_boards::Sim>),
}
pub use Board::{Other, ThreeH};

/// The same on both kinds of simulated board.
macro_rules! both {
    ($unit:expr, $b:ident => $e:expr) => {
        match &mut $unit.board {
            $crate::harness::any_board::Board::ThreeH(s) => {
                let $b = &mut s.b;
                $e
            }
            $crate::harness::any_board::Board::Other(s) => {
                let $b = &mut s.b;
                $e
            }
        }
    };
}
pub(crate) use both;

/// Where a model keeps the common properties.
pub struct Ids {
    pub power: (u32, u32),
    pub mode: (u32, u32),
    pub pm25: (u32, u32),
    pub temperature: (u32, u32),
    pub humidity: (u32, u32),
    pub rpm: (u32, u32),
    pub life: (u32, u32),
    pub hours: (u32, u32),
    pub lock: (u32, u32),
    pub sound: (u32, u32),
    pub light: (u32, u32),
    pub favorite: (u32, u32),
}

pub struct Unit {
    pub id: &'static str,
    pub board: Board,
}

/// For a unit whose functions are tried.
#[derive(Default)]
pub struct Setup {
    /// Header of the particle sensor's frames, 0x44 by default.
    pub sensor: Option<u8>,
    pub noisy_storage: bool,
}

impl Unit {
    /// At power-on, with everything fitted. The host answers every so many ms, 0: never.
    fn start(after_reset: AfterReset, host_step_ms: u64) -> Self {
        let id = image::board_id();
        let board = if id == "mb3" {
            ThreeH(Box::new(three_h::prepare_with(|o| (o.filter_tag, o.after_reset, o.host_step_ms) = (true, after_reset, host_step_ms))))
        } else {
            Other(Box::new(four_boards::start_with_tag(id, |o| (o.after_reset, o.host_step_ms) = (after_reset, host_step_ms))))
        };
        Unit { id, board }
    }

    // To try functions: known particles in the air, and a reset is the end.

    /// A board with everything fitted, which the host has probed.
    pub fn new(setup: Setup) -> Self {
        let mut u = Self::silent(setup);
        u.run(3500);
        assert_eq!(u.get(91, 1), "1");
        u
    }
    pub fn silent(setup: Setup) -> Self {
        let mut u = Self::start(AfterReset::Halt, 20);
        both!(u, b => {
            let mut p = b.pms.borrow_mut();
            (p.header, p.pm1, p.pm25, p.pm10, p.words[0]) = (setup.sensor.unwrap_or(0x44), 7, 60, 91, 640);
            b.ee.borrow_mut().noisy = setup.noisy_storage;
        });
        u
    }

    // To end runs: the application starts again after a reset.

    /// Running in a favorite level.
    pub fn running() -> Self {
        let mut u = Self::fresh();
        u.run(8000);
        for (s, p, v) in u.favorite_run() {
            u.change(s, p, v);
        }
        u.run(4000);
        assert!(u.clock() > 0, "{}: the fan does not run", u.id);
        u
    }
    /// At power-on.
    pub fn fresh() -> Self {
        Self::with_host(20)
    }
    /// With a host that answers every so many ms, 0: never.
    pub fn with_host(host_step_ms: u64) -> Self {
        Self::start(AfterReset::Boot, host_step_ms)
    }

    /// The board of the Elite, 4, 4 Pro or Smartmi.
    #[track_caller]
    pub fn one_of_four(&mut self) -> &mut ProductBoard {
        match &mut self.board {
            ThreeH(_) => panic!("not for the 3H"),
            Other(s) => &mut s.b,
        }
    }

    /// Whether the unit takes this value.
    #[track_caller]
    pub fn accepts(&mut self, siid: u32, piid: u32, value: &str) -> bool {
        self.set(siid, piid, value) == 0
    }
    /// It has to take it.
    #[track_caller]
    pub fn change(&mut self, siid: u32, piid: u32, value: &str) {
        assert_eq!(self.set(siid, piid, value), 0, "{siid}:{piid} {value}");
    }
    pub fn number(&mut self, id: (u32, u32)) -> Option<f64> {
        self.get(id.0, id.1).parse().ok().filter(|v| *v >= 0.0)
    }
    /// A setting that takes the value and gives it back.
    pub fn keeps(&mut self, id: (u32, u32), value: &str) -> bool {
        self.accepts(id.0, id.1, value) && self.get(id.0, id.1) == value
    }
    pub fn on(&mut self) {
        let p = self.ids().power;
        assert!(self.keeps(p, "true"), "{} does not switch on", self.id);
        self.run(5000);
    }
    pub fn clock(&mut self) -> u32 {
        both!(self, b => b.fan.borrow().clock_hz())
    }
    pub fn resets(&mut self) -> usize {
        both!(self, b => b.reset_log.len())
    }
    /// The I2C buses, the one of the settings memory first.
    pub fn buses(&self) -> &'static [usize] {
        match self.id {
            "mb3" | "meb1" => &[1, 3],
            "mb5" => &[1],
            "vb4" => &[2],
            _ => &[1, 2],
        }
    }
    pub fn blocked(&mut self, bus: usize) -> bool {
        let f = both!(self, b => b.mcu.sys.p.f4.i2c_faults.get())[bus];
        f.stuck || f.held > 0
    }
    /// Failed starts so far, with a check. A healthy one leaves 0.
    pub fn failed_starts(&mut self) -> Option<u32> {
        let id = self.id;
        let word = both!(self, b => {
            let read = |at| b.mcu.sys.p.probe_read(&b.mcu.sys, at, 4);
            match id {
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
    /// ones there. Where the program was.
    pub fn go_to(&mut self, address: u32) -> u32 {
        self.go_to_from(0, address)
    }
    /// The same at the level of an exception.
    pub fn go_to_from(&mut self, level: u32, address: u32) -> u32 {
        both!(self, b => {
            for _ in 0..100_000 {
                if b.mcu.cpu.ipsr & 0x1FF == level && b.mcu.cpu.regs.primask == 0 && b.mcu.cpu.regs.basepri == 0 && b.mcu.cpu.it_n == 0 {
                    break;
                }
                let next = b.mcu.ns() + 500;
                b.run_until_ns(next);
            }
            let left_at = b.mcu.cpu.regs.r[15];
            b.mcu.cpu.regs.r[15] = address & !1;
            b.mcu.cpu.sleeping = false;
            b.mcu.sys.cpu_sleeping.set(false);
            left_at
        })
    }
    /// An endless loop in RAM that nothing uses. Its address.
    pub fn endless_loop(&mut self) -> u32 {
        let id = self.id;
        both!(self, b => endless_loop(id, &mut b.mcu.mem))
    }
    /// The main program goes on there.
    pub fn hang(&mut self) {
        let at = self.endless_loop();
        self.go_to(at);
    }

    pub fn ids(&self) -> Ids {
        match self.id {
            "mb3" => Ids { power: (2, 2), mode: (2, 5), pm25: (3, 6), temperature: (3, 8), humidity: (3, 7), rpm: (10, 8), life: (4, 3), hours: (4, 5), lock: (7, 1), sound: (5, 1), light: (6, 1), favorite: (10, 10) },
            "za1" => Ids { power: (2, 1), mode: (2, 5), pm25: (3, 6), temperature: (3, 8), humidity: (3, 7), rpm: (10, 11), life: (4, 3), hours: (4, 5), lock: (7, 1), sound: (5, 1), light: (6, 1), favorite: (10, 10) },
            id => Ids { power: (2, 1), mode: (2, 4), pm25: (3, 4), temperature: (3, 7), humidity: (3, 1), rpm: (9, 1), life: (4, 1), hours: (4, 3), lock: (8, 1), sound: (6, 1), light: (13, 2), favorite: if id == "meb1" { (14, 1) } else { (9, 5) } },
        }
    }
    /// Power, the favorite mode and its level.
    pub fn favorite_run(&self) -> [(u32, u32, &'static str); 3] {
        let i = self.ids();
        [(i.power, "true"), (i.mode, "2"), (i.favorite, "9")].map(|((s, p), v)| (s, p, v))
    }
}

impl MiioLink for Unit {
    fn run(&mut self, ms: u64) {
        match &mut self.board {
            ThreeH(s) => s.run(ms),
            Other(s) => s.run(ms),
        }
    }
    fn host(&mut self) -> &mut MiioHost {
        both!(self, b => &mut b.host)
    }
    fn now_ms(&self) -> u64 {
        match &self.board {
            ThreeH(s) => s.now_ms(),
            Other(s) => s.now_ms(),
        }
    }
}
