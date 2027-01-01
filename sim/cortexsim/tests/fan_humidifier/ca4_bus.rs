//! An independent SHT3x peer watches PB10/PB11 edges. The ARM probe must
//! clock each data bit and ACK through GPIO before reporting it on USART1.

use super::{machine::Machine, request, CA4};
use cortexsim_core::{st::signals::HwEvent, system::System};
use std::collections::VecDeque;

const REQUEST: u32 = 0x70;
const READ: &[u8] = b"down get_properties 3 7 3 9 2 7\r";
const MISSING: &[u8] = b"result 3 7 -4004 3 9 -4004 2 7 0 124\r";
const WARM: &[u8] = b"result 3 7 0 25.0 3 9 0 50 2 7 0 124\r";
const DIRECT: [u32; 4] = [0xa637_1941, 0x3966, 0, 124]; // -0.5 °C and 65 %
const FRAME: [u8; 6] = [0x66, 0x66, 0x93, 0x80, 0x00, 0xa2];

// A script names the owner of SDA on each rising edge. No information is
// passed to the probe except the level seen by its GPIO input register.
#[derive(Debug, PartialEq)]
enum Edge {
    Start,
    Master(bool),
    Sensor(bool),
    Stop,
}
use Edge::*;

pub(super) struct Peer {
    script: VecDeque<Edge>,
    cursor: usize,
    last_clock_edge: Option<u64>,
}

impl Peer {
    fn new(sys: &System, frame: [u8; 6], nack: Option<usize>) -> Self {
        let st = &sys.p.st;
        // A listener outside peripheral space ends the CPU slice on each
        // pin transition so the peer can set SDA before the next clock.
        st.sig.listen(
            0xffff_0000,
            HwEvent::Pin {
                port: 1,
                pin: 10,
                level: true,
            }
            .bit(),
        );
        for pin in [10, 11] {
            st.drive_pin(sys, 1, pin, Some(true)); // ideal pull-ups
        }
        let mut peer = Self {
            script: VecDeque::new(),
            cursor: sys.p.soc.pin_events.borrow().len(),
            last_clock_edge: None,
        };
        peer.script.push_back(Start);
        for (index, byte) in [0x88, 0x2c, 0x06, 0x89].into_iter().enumerate() {
            if index == 3 {
                peer.stop();
                peer.script.push_back(Start);
            }
            peer.byte(byte, Master);
            let refused = nack == Some(index);
            peer.script.push_back(Sensor(refused));
            if refused {
                peer.stop();
                return peer;
            }
        }
        for (index, byte) in frame.into_iter().enumerate() {
            peer.byte(byte, Sensor);
            peer.script.push_back(Master(index == 5)); // final NACK
        }
        peer.stop();
        peer
    }

    fn stop(&mut self) {
        // Exactly one rising SCL with SDA low before SDA rises.
        self.script.extend([Master(false), Stop]);
    }

    fn byte(&mut self, value: u8, owner: fn(bool) -> Edge) {
        self.script
            .extend((0..8).rev().map(|bit| owner(value & (1 << bit) != 0)));
    }

    pub(super) fn poll(&mut self, sys: &System) {
        let st = &sys.p.st;
        let events = sys.p.soc.pin_events.borrow();
        for edge in &events[self.cursor..] {
            assert_eq!(edge.port, 1, "unexpected GPIO edge");
            let port = st.ports.borrow()[1];
            assert_eq!(port.moder, (1 << 20) | (1 << 22));
            assert_eq!(port.otyper, (1 << 10) | (1 << 11));
            // The synthetic 48 MHz peer must see at least 5 µs per half-cycle.
            if edge.pin == 10 {
                if let Some(previous) = self.last_clock_edge.replace(edge.cycle) {
                    let cycles = edge.cycle - previous;
                    assert!(cycles >= 240, "SCL changed after {cycles} CPU cycles");
                }
            }
            match (edge.pin, edge.level) {
                (11, high) if st.level(1, 10) => {
                    let event = if high { Stop } else { Start };
                    assert_eq!(self.script.pop_front(), Some(event));
                }
                (11, _) => {} // master is setting up SDA while SCL is low
                (10, false) => {
                    // Pull SDA low only during a sensor-driven zero.
                    let release = self.script.front() != Some(&Sensor(false));
                    st.drive_pin(sys, 1, 11, Some(release));
                }
                (10, true) => {
                    let data = st.level(1, 11);
                    match self.script.front() {
                        Some(Sensor(_)) => {
                            assert_ne!(port.odr & (1 << 11), 0, "master must release SDA");
                            assert_eq!(self.script.pop_front(), Some(Sensor(data)));
                        }
                        _ => assert_eq!(self.script.pop_front(), Some(Master(data))),
                    }
                }
                _ => panic!("unexpected GPIOB pin {}", edge.pin),
            }
        }
        self.cursor = events.len();
    }
}

pub(super) fn check_released(sys: &System) {
    let port = sys.p.st.ports.borrow()[1];
    let lines = (1 << 10) | (1 << 11);
    assert_eq!(port.moder, (1 << 20) | (1 << 22));
    assert_eq!(port.otyper, lines);
    assert_eq!(port.afr, [0; 2]);
    assert_eq!(port.pupdr, 0);
    assert_eq!(port.odr, lines);
    assert!(sys.p.st.level(1, 10) && sys.p.st.level(1, 11));
}

pub(super) fn shared_sample(m: &mut Machine, frame: [u8; 6]) {
    transfer(m, frame, None);
}

fn transfer(m: &mut Machine, frame: [u8; 6], nack: Option<usize>) {
    m.ca4_bus = Some(Peer::new(&m.mcu.sys, frame, nack));
    m.write_input(REQUEST, 1);
    // Deliberately valid, different direct data. A failed transfer must
    // neither fall back to this frame nor retain an earlier reading.
    m.sample(&DIRECT);
    assert_eq!(m.output(REQUEST), 0);
    assert!(m.ca4_bus.as_ref().unwrap().script.is_empty());
}

fn sample(m: &mut Machine, frame: [u8; 6], nack: Option<usize>, expected: &[u8]) {
    transfer(m, frame, nack);
    request(m, READ, expected);
}

#[test]
fn nack_at_either_address_or_command_byte_stops_and_recovers() {
    let mut m = CA4.boot();
    sample(&mut m, FRAME, None, WARM);
    for index in 0..4 {
        sample(&mut m, FRAME, Some(index), MISSING);
        sample(&mut m, FRAME, None, WARM);
    }
}

#[test]
fn both_crcs_are_checked_and_the_next_sample_recovers() {
    let mut m = CA4.boot();
    for index in [2, 5] {
        let mut bad = FRAME;
        bad[index] ^= 1;
        sample(&mut m, FRAME, None, WARM);
        sample(&mut m, bad, None, MISSING);
        sample(
            &mut m,
            [0x60, 0x00, 0xd4, 0x98, 0x00, 0xfb],
            None,
            b"result 3 7 0 20.6 3 9 0 59 2 7 0 124\r",
        );
    }
}

#[test]
fn request_is_one_shot_and_reset_discards_an_unconsumed_request() {
    let mut m = CA4.boot();
    sample(&mut m, FRAME, None, WARM);
    for reset in [false, true] {
        if reset {
            m.write_input(REQUEST, 1);
            m.reset();
            CA4.startup(&mut m);
            assert_eq!(m.output(REQUEST), 0);
        }
        m.sample(&DIRECT);
        request(&mut m, READ, b"result 3 7 0 -0.5 3 9 0 65 2 7 0 124\r");
    }
}

#[test]
fn gpio_conversion_rounds_each_scale_before_reporting() {
    let mut m = CA4.boot();
    let get = b"down get_properties 3 8 3 7 3 9\r";
    for (frame, expected) in [
        (
            [0x4c, 0, 0xbc, 0x80, 0, 0xa2],
            "result 3 8 0 44.5 3 7 0 7.0 3 9 0 50\r",
        ),
        (
            [0x10, 0, 0xef, 0x80, 0, 0xa2],
            "result 3 8 0 -29.3 3 7 0 -34.1 3 9 0 50\r",
        ),
    ] {
        transfer(&mut m, frame, None);
        request(&mut m, get, expected.as_bytes());
        transfer(&mut m, frame, Some(3));
        request(&mut m, get, b"result 3 8 -4004 3 7 -4004 3 9 -4004\r");
    }
}
