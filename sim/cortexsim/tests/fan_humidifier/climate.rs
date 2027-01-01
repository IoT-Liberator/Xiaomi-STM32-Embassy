//! A scripted SHT3x peer on ZA5 I2C2. Validate every START, byte and STOP
//! independently of the probe, then read the result over USART1.

use super::{machine::Machine, request, ZA3, ZA4, ZA5, ZA5_V18};
use cortexsim_core::soc::{Context, I2cDevice};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

const GET: &[u8] = b"down get_properties 7 7 7 1\r";
const MISSING: &[u8] = b"result 7 7 -4004 7 1 -4004\r";
const WARM: [u8; 6] = [0x66, 0x66, 0x93, 0x80, 0x00, 0xa2]; // 25.0 °C, 50 %
const COLD: [u8; 6] = [0x41, 0x19, 0x37, 0xa6, 0x66, 0x39]; // -0.5 °C, 65 %

#[derive(Debug, PartialEq)]
enum Event {
    StartWrite(u8),
    StartRead(u8),
    Write(u8),
    Read(u8),
    Stop,
    Nack,
}
use Event::*;

#[derive(Clone, Default)]
struct Bus(Rc<RefCell<VecDeque<Event>>>);

impl Bus {
    fn attach(m: &Machine) -> Self {
        let bus = Self::default();
        for address in [0x44, 0x45, 0x50] {
            m.attach_i2c2(
                address,
                Rc::new(RefCell::new(Target {
                    address,
                    bus: bus.clone(),
                })),
            );
        }
        bus
    }

    fn expect(&self, sequence: impl IntoIterator<Item = Event>) {
        self.0.borrow_mut().extend(sequence);
    }

    fn measurement(&self, address: u8, frame: [u8; 6]) {
        self.expect([
            StartWrite(address),
            Write(0x24),
            Write(0),
            Stop,
            StartRead(address),
        ]);
        self.expect(frame.into_iter().map(Read));
        self.expect([Stop]);
    }

    #[track_caller]
    fn transfer(&self, m: &mut Machine) {
        m.sample(&[]);
        assert!(
            self.0.borrow().is_empty(),
            "missing I2C events: {:?}",
            self.0
        );
    }

    #[track_caller]
    fn sample(&self, m: &mut Machine, expected: &[u8]) {
        self.transfer(m);
        request(m, GET, expected);
    }
}

pub(super) fn shared_sample(m: &mut Machine, frame: [u8; 6]) {
    let bus = Bus::attach(m);
    bus.measurement(0x44, frame);
    bus.transfer(m);
}

struct Target {
    address: u8,
    bus: Bus,
}

impl Target {
    fn accept(&self, event: Event) -> bool {
        let mut events = self.bus.0.borrow_mut();
        assert_eq!(events.pop_front(), Some(event));
        if events.front() == Some(&Nack) {
            events.pop_front();
            false
        } else {
            true
        }
    }
}

impl I2cDevice for Target {
    fn start(&mut self, _: &dyn Context, read: bool) -> bool {
        self.accept(if read {
            StartRead(self.address)
        } else {
            StartWrite(self.address)
        })
    }

    fn write(&mut self, _: &dyn Context, byte: u8) -> bool {
        self.accept(Write(byte))
    }

    fn read(&mut self, _: &dyn Context) -> u8 {
        match self.bus.0.borrow_mut().pop_front() {
            Some(Read(byte)) => byte,
            event => panic!("unexpected I2C read, expected {event:?}"),
        }
    }

    fn stop(&mut self, _: &dyn Context) {
        assert!(self.accept(Stop));
    }
}

#[test]
fn za5_tries_the_alternate_address_only_after_address_nack() {
    let mut m = ZA5.boot();
    let bus = Bus::attach(&m);
    bus.expect([StartWrite(0x44), Nack, Stop]);
    bus.measurement(0x45, COLD);
    bus.sample(&mut m, b"result 7 7 0 -0.5 7 1 0 65\r");

    bus.expect([StartWrite(0x44), Nack, Stop, StartWrite(0x45), Nack, Stop]);
    bus.sample(&mut m, MISSING);
    bus.measurement(0x44, WARM);
    bus.sample(&mut m, b"result 7 7 0 25.0 7 1 0 50\r");
    m.reset();
    ZA5.startup(&mut m);
    request(&mut m, GET, MISSING);
}

#[test]
fn za5_drops_stale_data_after_either_crc_error_or_invalid_words() {
    let mut m = ZA5.boot();
    let bus = Bus::attach(&m);
    let mut bad_temperature_crc = WARM;
    bad_temperature_crc[2] ^= 1;
    let mut bad_humidity_crc = WARM;
    bad_humidity_crc[5] ^= 1;
    for invalid in [
        bad_temperature_crc,
        bad_humidity_crc,
        [0x66, 0x66, 0x93, 0xff, 0xff, 0xac], // unavailable humidity, correct CRC
        [0x00, 0x00, 0x81, 0x80, 0x00, 0xa2], // -45 °C, outside the fan's range
    ] {
        bus.measurement(0x44, COLD);
        bus.sample(&mut m, b"result 7 7 0 -0.5 7 1 0 65\r");
        bus.measurement(0x44, invalid);
        bus.sample(&mut m, MISSING);
    }
}

#[test]
fn za5_releases_the_bus_after_a_rejected_command_or_busy_read() {
    let mut m = ZA5.boot();
    let bus = Bus::attach(&m);
    for failure in [
        vec![StartWrite(0x44), Write(0x24), Nack, Stop],
        vec![StartWrite(0x44), Write(0x24), Write(0), Nack, Stop],
        vec![
            StartWrite(0x44),
            Write(0x24),
            Write(0),
            Stop,
            StartRead(0x44),
            Nack,
            Stop,
        ],
    ] {
        bus.measurement(0x44, WARM);
        bus.sample(&mut m, b"result 7 7 0 25.0 7 1 0 50\r");
        bus.expect(failure);
        bus.sample(&mut m, MISSING);
    }
    bus.measurement(0x44, COLD);
    bus.sample(&mut m, b"result 7 7 0 -0.5 7 1 0 65\r");
}

#[test]
fn legacy_fans_leave_the_shared_eeprom_bus_untouched() {
    for board in [ZA3, ZA4] {
        let mut m = board.boot();
        Bus::attach(&m);
        m.sample(&[]);
        request(&mut m, board.dialect.read, board.dialect.off);
    }
}

#[test]
fn za5_mixed_reads_distinguish_a_real_sample_from_unavailable_climate() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        let bus = Bus::attach(&m);
        let get = b"down get_properties 7 1 2 1 7 7 6 8\r";
        let missing = b"result 7 1 -4004 2 1 0 true 7 7 -4004 6 8 0 43\r";
        request(&mut m, b"down set_properties 6 8 43\r", b"result 6 8 0\r");
        request(&mut m, get, missing);

        // A genuine reading can equal the provisional values seen at startup.
        bus.measurement(0x44, WARM);
        bus.transfer(&mut m);
        request(
            &mut m,
            get,
            b"result 7 1 0 50 2 1 0 true 7 7 0 25.0 6 8 0 43\r",
        );

        let mut corrupt = WARM;
        corrupt[5] ^= 1;
        bus.measurement(0x44, corrupt);
        bus.transfer(&mut m);
        request(&mut m, get, missing);
        bus.measurement(0x44, COLD);
        bus.transfer(&mut m);
        request(
            &mut m,
            get,
            b"result 7 1 0 65 2 1 0 true 7 7 0 -0.5 6 8 0 43\r",
        );
    }
}
