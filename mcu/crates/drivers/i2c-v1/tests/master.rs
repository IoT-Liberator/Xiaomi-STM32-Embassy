//! The master against a small model of the controller and one device. Each access of the
//! software can come late by any time.
use drv_i2c_v1::{Error, Master, Port, Reg};
use embedded_hal::i2c::{I2c, NoAcknowledgeSource, Operation};

const BYTE: u64 = 90;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Idle,
    Started,
    Addressed,
    Write,
    Read,
    /// The device was refused and has let SDA go.
    Ended,
}

struct Bus {
    now: u64,
    /// Longest delay before an access, and the state of the dice.
    late: u64,
    dice: u64,
    masked: bool,
    cr1: u16,
    sr1: u16,
    setup: [u16; 3],
    phase: Phase,
    reading: bool,
    data: Option<u8>,
    shift: Option<u8>,
    /// Byte on the wire and when it ends.
    wire: Option<(u8, u64)>,
    pos_ack: bool,
    /// Clocks the device needs before it lets SDA go.
    held: u8,
    stuck: bool,
    /// The input filter keeps an old low level of SCL and of SDA. An edge ends it.
    kept: [bool; 2],
    present: bool,
    memory: [u8; 32],
    at: usize,
    written: Vec<u8>,
    stops: u32,
    scl: bool,
    sda: bool,
    clocks: u32,
    dead: bool,
}

impl Bus {
    fn new(late: u64, seed: u64) -> Self {
        Self {
            now: 0,
            late,
            dice: seed | 1,
            masked: false,
            cr1: 1,
            sr1: 0,
            setup: [36, 180, 37],
            phase: Phase::Idle,
            reading: false,
            data: None,
            shift: None,
            wire: None,
            pos_ack: true,
            held: 0,
            stuck: false,
            kept: [false; 2],
            present: true,
            // First bits low: a byte too many blocks the bus.
            memory: std::array::from_fn(|i| i as u8 + 1),
            at: 0,
            written: vec![],
            stops: 0,
            scl: true,
            sda: true,
            clocks: 0,
            dead: false,
        }
    }
    fn dice(&mut self) -> u64 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        self.dice
    }
    fn next_byte(&mut self) {
        if self.phase == Phase::Read && self.wire.is_none() && self.shift.is_none() {
            self.wire = Some((self.memory[self.at % 32], self.now + BYTE));
            self.at += 1;
        }
    }
    /// A byte that ended, then what was asked for meanwhile.
    fn settle(&mut self) {
        while let Some((byte, end)) = self.wire {
            if self.now < end || self.dead {
                break;
            }
            self.wire = None;
            if self.reading {
                let bit = self.cr1 & 1 << 10 != 0;
                let ack = if self.cr1 & 1 << 11 != 0 {
                    std::mem::replace(&mut self.pos_ack, bit)
                } else {
                    bit
                };
                if self.data.is_none() {
                    self.data = Some(byte);
                    self.sr1 |= 1 << 6;
                } else {
                    self.shift = Some(byte);
                    self.sr1 |= 1 << 2;
                }
                if !ack {
                    self.phase = Phase::Ended;
                }
                let now = std::mem::replace(&mut self.now, end);
                if self.cr1 & 3 << 8 == 0 {
                    self.next_byte();
                }
                self.now = now;
            } else {
                self.written.push(byte);
                match self.data.take() {
                    Some(next) => {
                        self.wire = Some((next, end + BYTE));
                        self.sr1 |= 1 << 7;
                    }
                    None => self.sr1 |= 1 << 2,
                }
            }
        }
        if self.wire.is_some() || self.dead {
            return;
        }
        if self.cr1 & 1 << 9 != 0 {
            self.cr1 &= !(1 << 9);
            self.sr1 &= !(1 << 7);
            if self.phase == Phase::Read && self.memory[self.at % 32] < 0x80 {
                self.held = self.memory[self.at % 32].leading_zeros() as u8;
                self.stuck = true;
            }
            self.phase = Phase::Idle;
            self.stops += 1;
        }
        if self.cr1 & 1 << 8 != 0 {
            if self.phase == Phase::Idle && (self.held > 0 || self.stuck || self.kept != [false; 2])
            {
                return;
            }
            self.cr1 &= !(1 << 8);
            self.sr1 = 1;
            self.phase = Phase::Started;
        }
    }
}

impl Port for Bus {
    fn read(&mut self, reg: Reg) -> u16 {
        self.pass();
        match reg {
            Reg::Cr1 => self.cr1,
            Reg::Cr2 => self.setup[0],
            Reg::Ccr => self.setup[1],
            Reg::Trise => self.setup[2],
            Reg::Sr1 => self.sr1,
            Reg::Sr2 => {
                if self.phase == Phase::Addressed {
                    self.sr1 &= !2;
                    if self.reading {
                        self.phase = Phase::Read;
                        self.pos_ack = true;
                        self.next_byte();
                    } else {
                        self.phase = Phase::Write;
                        self.sr1 |= 1 << 7;
                    }
                }
                let kept = self.kept != [false; 2];
                let busy = self.phase != Phase::Idle || self.held > 0 || self.stuck || kept;
                u16::from(busy) << 1
            }
            Reg::Dr => {
                let byte = self.data.take().expect("nothing was received");
                self.data = self.shift.take();
                self.sr1 &= !(1 << 2);
                if self.data.is_none() {
                    self.sr1 &= !(1 << 6);
                }
                self.next_byte();
                byte.into()
            }
        }
    }
    fn write(&mut self, reg: Reg, value: u16) {
        self.pass();
        match reg {
            Reg::Cr1 if value & 1 << 15 != 0 => {
                self.setup = [0; 3];
                self.stuck = false;
                self.cr1 = 0;
                self.sr1 = 0;
                self.phase = Phase::Idle;
                (self.data, self.shift, self.wire) = (None, None, None);
            }
            Reg::Cr1 => self.cr1 = value,
            Reg::Cr2 => self.setup[0] = value,
            Reg::Ccr => self.setup[1] = value,
            Reg::Trise => self.setup[2] = value,
            Reg::Sr1 => self.sr1 &= value | !0xDF00,
            Reg::Sr2 => {}
            Reg::Dr if self.phase == Phase::Started => {
                self.sr1 = 0;
                self.reading = value & 1 != 0;
                if self.present {
                    self.sr1 = 2;
                    self.phase = Phase::Addressed;
                } else {
                    self.sr1 = 1 << 10;
                    self.phase = Phase::Ended;
                }
            }
            Reg::Dr => {
                self.sr1 &= !(1 << 2);
                if self.wire.is_none() {
                    self.wire = Some((value as u8, self.now + BYTE));
                } else {
                    self.data = Some(value as u8);
                    self.sr1 &= !(1 << 7);
                }
            }
        }
        self.settle();
    }
    fn now_us(&mut self) -> u64 {
        self.pass();
        self.now
    }
    fn at_once<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.masked = true;
        let out = f(self);
        self.masked = false;
        out
    }
    fn by_hand(&mut self, _: bool) {}
    fn scl(&mut self, high: bool) {
        if high && !self.scl {
            self.clocks += 1;
            if self.held != u8::MAX {
                self.held = self.held.saturating_sub(1);
            }
        }
        self.kept[0] &= high == self.scl;
        self.scl = high;
    }
    fn sda(&mut self, high: bool) {
        self.kept[1] &= high == self.sda;
        self.sda = high;
    }
    fn sda_high(&mut self) -> bool {
        self.held == 0
    }
}

impl Bus {
    fn pass(&mut self) {
        self.now += 1;
        // Now and then an interrupt.
        if !self.masked && self.late > 0 && self.dice().is_multiple_of(4) {
            self.now += self.dice() % self.late;
        }
        self.settle();
    }
}

/// The bus stays with the test: the master borrows it.
struct Lent<'a>(&'a mut Bus);
impl Port for Lent<'_> {
    fn read(&mut self, reg: Reg) -> u16 {
        self.0.read(reg)
    }
    fn write(&mut self, reg: Reg, value: u16) {
        self.0.write(reg, value);
    }
    fn now_us(&mut self) -> u64 {
        self.0.now_us()
    }
    fn at_once<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.0.masked = true;
        let out = f(self);
        self.0.masked = false;
        out
    }
    fn by_hand(&mut self, on: bool) {
        self.0.by_hand(on);
    }
    fn scl(&mut self, high: bool) {
        self.0.scl(high);
    }
    fn sda(&mut self, high: bool) {
        self.0.sda(high);
    }
    fn sda_high(&mut self) -> bool {
        self.0.sda_high()
    }
}

#[test]
fn reads_of_every_length_end_well_however_late_the_software_is() {
    for late in [0, 60, 400, 3000] {
        for seed in 1..60 {
            for count in 1..=9 {
                let mut bus = Bus::new(late, seed * 7919);
                let mut master = Master::new(Lent(&mut bus), 1_000_000);
                for round in 0..3 {
                    let mut bytes = vec![0; count];
                    let done = master.write_read(0x50, &[0x12, 0x34], &mut bytes);
                    assert_eq!(done, Ok(()), "late {late}, {count} bytes, round {round}");
                    for (i, byte) in bytes.iter().enumerate() {
                        assert_eq!(usize::from(*byte), (round * count + i) % 32 + 1);
                    }
                }
                assert_eq!((bus.held, bus.stuck, bus.clocks), (0, false, 0));
                assert_eq!(bus.at, 3 * count, "no byte too many");
                assert_eq!(bus.written, [0x12, 0x34].repeat(3));
            }
        }
    }
}

#[test]
fn parts_of_one_direction_are_one_transfer() {
    let mut bus = Bus::new(0, 1);
    let mut master = Master::new(Lent(&mut bus), 10_000);
    let (mut a, mut b) = ([0; 2], [0; 3]);
    let mut parts = [
        Operation::Write(&[1]),
        Operation::Write(&[2, 3]),
        Operation::Read(&mut a),
        Operation::Read(&mut b),
    ];
    assert_eq!(master.transaction(0x28, &mut parts), Ok(()));
    assert_eq!((a, b), ([1, 2], [3, 4, 5]));
    assert_eq!(master.write(0x28, &[]), Ok(()));
    assert_eq!(bus.written, [1, 2, 3]);
}

#[test]
fn a_device_that_is_not_there_is_no_fault_of_the_bus() {
    let mut bus = Bus::new(0, 1);
    bus.present = false;
    let mut master = Master::new(Lent(&mut bus), 5000);
    for _ in 0..3 {
        assert_eq!(
            master.write(0x44, &[0xFD]),
            Err(Error::Nack(NoAcknowledgeSource::Address))
        );
    }
    assert_eq!((bus.stops, bus.clocks), (3, 0));
}

#[test]
fn a_blocked_bus_is_freed_by_the_transfer_that_finds_it() {
    for (held, stuck) in [(1, false), (9, false), (0, true), (5, true)] {
        let mut bus = Bus::new(0, 1);
        let mut master = Master::new(Lent(&mut bus), 5000);
        assert_eq!(master.write(0x50, &[7]), Ok(()));
        (bus.held, bus.stuck) = (held, stuck);
        bus.scl = true;
        let mut master = Master::new(Lent(&mut bus), 5000);
        // A held line is freed at the start already, a stuck controller now.
        assert_eq!(master.write(0x50, &[8]), Ok(()));
        assert_eq!(master.write(0x50, &[9]), Ok(()));
        // One more belongs to the START and STOP behind them.
        assert_eq!(bus.clocks, u32::from(held) + 1);
        assert_eq!(bus.setup, [36, 180, 37], "the clock is set up again");
    }
}

/// Both lines are high, and still the controller sees a busy bus, also after its reset.
#[test]
fn an_input_filter_that_keeps_an_old_level_gets_its_edge() {
    for kept in [[true, false], [false, true], [true, true]] {
        let mut bus = Bus::new(0, 1);
        bus.kept = kept;
        bus.write(Reg::Cr1, 1 << 15);
        bus.write(Reg::Cr1, 1);
        assert_eq!(bus.read(Reg::Sr2), 2, "the reset alone does not help");
        bus.setup = [36, 180, 37];
        let mut master = Master::new(Lent(&mut bus), 5000);
        assert_eq!(master.write(0x50, &[7]), Ok(()), "{kept:?}");
        assert_eq!((bus.kept, bus.clocks), ([false; 2], 1));
        assert_eq!(bus.written, [7]);
    }
}

#[test]
fn a_line_that_nobody_can_free_costs_little_time() {
    let mut bus = Bus::new(0, 1);
    bus.held = u8::MAX;
    let mut master = Master::new(Lent(&mut bus), 5000);
    for _ in 0..3 {
        assert_eq!(master.write(0x50, &[7]), Err(Error::Blocked));
    }
    assert!(bus.now < 3000, "{} us", bus.now);
    bus.held = 0;
    let mut master = Master::new(Lent(&mut bus), 5000);
    assert_eq!(master.write(0x50, &[7]), Ok(()));
}

#[test]
fn a_controller_that_stops_in_a_transfer_is_set_up_again() {
    let mut bus = Bus::new(0, 1);
    bus.dead = true;
    let mut master = Master::new(Lent(&mut bus), 5000);
    assert_eq!(master.write(0x50, &[7]), Err(Error::Timeout));
    bus.dead = false;
    let mut master = Master::new(Lent(&mut bus), 5000);
    assert_eq!(master.write(0x50, &[7]), Ok(()));
}
