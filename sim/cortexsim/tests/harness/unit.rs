//! The selected product for cross-hardware scenarios such as restart and
//! the feature table. Slot and Transfer denote the two CortexSim image APIs.
//! Both use the same Sim runner, register checks and host.
pub use super::miio::MiioLink;
// profile.rs supplies the expected property IDs, buses and timer characteristics.
use super::{
    endless_loop, image,
    sim::{SlotSim, TransferSim},
};
use cortexsim_core::cpu::Memory;
use cortexsim_purifier::board::AfterReset;
use cortexsim_purifier::miio::MiioHost;
use cortexsim_purifier::product::ProductBoard;

pub enum Board {
    Slot(Box<SlotSim>),
    Transfer(Box<TransferSim>),
}
pub use Board::{Slot, Transfer};

/// The same on both kinds of simulated board.
macro_rules! both {
    ($unit:expr, $b:ident => $e:expr) => {
        match &mut $unit.board {
            $crate::harness::unit::Board::Slot(s) => {
                let $b = &mut s.b;
                $e
            }
            $crate::harness::unit::Board::Transfer(s) => {
                let $b = &mut s.b;
                $e
            }
        }
    };
}
pub(crate) use both;

pub struct Unit {
    pub id: &'static str,
    pub board: Board,
}

/// Independent stimuli. Only the 4 and 4 Pro have a separate upper lid.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Contact {
    Door,
    Lid,
}

impl Contact {
    pub fn fitted() -> &'static [Self] {
        match image::reference_board_id() {
            "mb5" | "vb4" => &[Self::Door, Self::Lid],
            _ => &[Self::Door],
        }
    }

    pub fn set(self, u: &mut Unit, open: bool) {
        match self {
            Self::Door => u.door(open),
            Self::Lid => u.transfer().set_lid(open),
        }
    }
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
    fn start(after_reset: AfterReset, host_step_ms: u64, filter_tag: bool) -> Self {
        let id = image::reference_board_id();
        let board = match super::profile::product(image::selected_model()).board {
            purifier_models::Hardware::Mb3 => Slot(Box::new(image::slot_with(|o| {
                (o.filter_tag, o.after_reset, o.host_step_ms) =
                    (filter_tag, after_reset, host_step_ms);
            }))),
            _ => Transfer(Box::new(image::transfer_with(id, |o| {
                (o.filter_tag, o.after_reset, o.host_step_ms) =
                    (filter_tag, after_reset, host_step_ms);
            }))),
        };
        Unit { id, board }
    }

    /// One host, no tag, and a reset ends the test.
    pub fn startup() -> Self {
        Self::start(AfterReset::Halt, 20, false)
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
        let mut u = Self::start(AfterReset::Halt, 20, true);
        both!(u, b => {
            let mut p = b.pms.borrow_mut();
            (p.header, p.pm1, p.pm25, p.pm10) = (setup.sensor.unwrap_or(0x44), 7, 60, 91);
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
        Self::start(AfterReset::Boot, host_step_ms, true)
    }

    /// GPIO and flash fixtures supplied by the transfer model.
    #[track_caller]
    pub fn transfer(&mut self) -> &mut ProductBoard {
        match &mut self.board {
            Slot(_) => panic!("this scenario needs a transfer image"),
            Transfer(s) => &mut s.b,
        }
    }

    /// Whether the unit takes this value.
    #[track_caller]
    pub fn accepts(&mut self, siid: u32, piid: u32, value: &str) -> bool {
        self.set(siid, piid, value) == 0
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
    /// Send a frame through the UART at the current time, independent of the sensor schedule.
    pub fn send_particle_frame(&mut self) {
        both!(self, b => {
            let mut sensor = b.pms.borrow_mut();
            let frame = sensor.frame();
            sensor.send(b.now_ps(), &frame);
        });
    }
    /// The entire visible display RAM in row order, including when the panel is off.
    pub fn frame(&self) -> Vec<u8> {
        match &self.board {
            Slot(s) => s.b.oled.borrow().ram_frame(96),
            Transfer(s) => s.b.display.frame(),
        }
    }
    pub fn panel_lit(&self) -> bool {
        match &self.board {
            Slot(s) => s.b.oled.borrow().on,
            Transfer(s) => s.b.display.on(),
        }
    }
    /// Hold the pair of keys that resets, for `ms`. The lines sent since.
    pub fn hold_pair(&mut self, ms: u64) -> Vec<String> {
        let from = self.host().lines.len();
        for down in [true, false] {
            match &mut self.board {
                Slot(s) => {
                    s.b.set_touch(down);
                    s.b.set_button(down);
                }
                Transfer(s) if s.b.touch.is_some() => s.b.set_touch(if down { 6 } else { 0 }),
                Transfer(s) => {
                    s.b.set_key(0, down);
                    s.b.set_key(1, down);
                }
            }
            self.run(if down { ms } else { 1500 });
        }
        self.host().lines[from..]
            .iter()
            .map(|l| l.1.clone())
            .collect()
    }

    pub fn door(&mut self, open: bool) {
        match &mut self.board {
            Slot(s) => s.b.set_door(open),
            Transfer(s) => s.b.set_guard(open),
        }
    }
    pub fn clock(&mut self) -> u32 {
        both!(self, b => b.fan.borrow().clock_hz())
    }
    pub fn resets(&mut self) -> usize {
        both!(self, b => b.reset_log.len())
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
        both!(self, b => endless_loop(&mut b.mcu.mem))
    }
    /// The main program goes on there.
    pub fn hang(&mut self) {
        let at = self.endless_loop();
        self.go_to(at);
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
            Slot(s) => s.run(ms),
            Transfer(s) => s.run(ms),
        }
    }
    fn host(&mut self) -> &mut MiioHost {
        both!(self, b => &mut b.host)
    }
    fn now_ms(&self) -> u64 {
        match &self.board {
            Slot(s) => s.now_ms(),
            Transfer(s) => s.now_ms(),
        }
    }
}
