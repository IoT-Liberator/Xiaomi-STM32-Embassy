//! Run with firmware/particle-diagnostics/test.sh. The non-installable ARM
//! probe exposes Monitor's byte and deadline interface to this synthetic
//! peer. Only the peer supplies the temporary local grant. The shipping
//! radio path and UART pin bindings are exercised by the application suites.

#[path = "../firmware/particle-diagnostics/src/mailbox.rs"]
mod mailbox;

use cortexsim_core::chip::STM32F412RE;
use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::{Mcu, Stop};
use firmware_scenarios::FlashSnapshot;
use firmware_scenarios::{assembly::Product, elf::Elf};
use mailbox::*;

const RAM: u32 = 0x2000_0000;
const LOCAL: u32 = 90_000;
const RADIO: u32 = 0;
const WAKE: &[u8] = &[0x43, 0x4d, 0xe4, 0, 1, 1, 0x75];
// Independent expectations for the service 91 v1 status bytes.
const PENDING: u8 = 1;
const RECEIVING: u8 = 2;
const COMPLETE: u8 = 3;
const TIMEOUT: u8 = 4;
const OVERFLOW: u8 = 5;
const FAILED: u8 = 6;
const RECOVERING: u8 = 7;
const TX: u8 = 1;
const RESPONSE: u8 = 2;
const MEASUREMENT: u8 = 4;
const ACK: &[u8] = &[0x16, 2, 0x0b, 7, 0xd6];

struct Peer(Mcu);

impl Peer {
    fn boot(id: &str, permit: bool) -> Self {
        let path =
            std::env::var_os("PARTICLE_PROBE_ELF").expect("run particle-diagnostics/test.sh");
        let probe = Elf::parse(&std::fs::read(path).unwrap()).unwrap();
        let chip = if id == "mb3" {
            &STM32F412RE
        } else {
            Product::by_id(id).unwrap().chip
        };
        let mut mcu = Mcu::new(chip);
        mcu.sys.strict.on.set(true);
        assert!((RAM + 1024..RAM + 32 * 1024).contains(&probe.entry));
        for segment in probe.segments {
            assert!(segment.paddr >= RAM + 1024);
            assert!(segment.paddr + segment.data.len() as u32 <= RAM + 32 * 1024);
            mcu.load(&segment.data, segment.paddr);
        }
        // Only this peer supplies the reset vectors. The probe has no flash.
        mcu.mem.write32(RAM, RAM + 48 * 1024);
        mcu.mem.write32(RAM + 4, probe.entry | 1);
        mcu.load(id.as_bytes(), PROFILE);
        mcu.mem.write32(ACTION, BOOT);
        if permit {
            mcu.mem.write32(PERMIT, MARKER);
        }
        mcu.start_at_vector_table(RAM);
        let mut peer = Self(mcu);
        assert_eq!(peer.completed(), permit);
        peer
    }

    fn completed(&mut self) -> bool {
        let cpu = &mut self.0;
        // Bound instruction execution separately from the supplied UART time.
        for _ in 0..128 {
            let result = cpu.run_until(cpu.now() + 1024, &mut |_, _| Ok(None));
            assert_eq!(result, Stop::Reached);
            if cpu.mem.read32(ACTION) == 0 {
                return true;
            }
        }
        false
    }

    fn exchange(&mut self, at: u32, op: u32, arg: u32, grant: u32, bytes: &[u8]) -> Vec<u8> {
        assert!(bytes.len() <= CAPACITY);
        self.0.mem.write32(TIME_MS, at);
        self.0.mem.write32(ARG, arg);
        self.0.mem.write32(LOCAL_UNTIL, grant);
        self.0.mem.write32(LENGTH, bytes.len() as u32);
        self.0.load(bytes, BODY);
        self.0.mem.write32(ACTION, op);
        assert!(
            self.completed(),
            "probe stopped responding to action {op} at {at}"
        );
        let n = self.0.mem.read32(LENGTH);
        assert!(n <= CAPACITY as u32);
        (0..n).map(|i| self.0.mem.read8(BODY + i)).collect()
    }

    fn get(&mut self, at: u32, piid: u32) -> Vec<u8> {
        self.exchange(at, GET, piid, RADIO, &[])
    }
    fn set(&mut self, at: u32, grant: u32, piid: u32, data: &[u8]) -> bool {
        self.exchange(at, SET, piid, grant, data) == [1]
    }
    fn receive(&mut self, at: u32, data: &[u8]) -> Vec<u8> {
        self.exchange(at, RECEIVE, 0, RADIO, data)
    }
    fn poll(&mut self, at: u32) -> Vec<u8> {
        self.exchange(at, POLL, 1, RADIO, &[])
    }
    fn transmit(&mut self, at: u32, bytes: &[u8]) {
        assert_eq!(self.poll(at), [&[1][..], bytes].concat());
        assert_eq!(self.poll(at), [1], "repeated a pending write");
        self.exchange(at + 1, TRANSMITTED, 1, RADIO, &[]);
    }
    fn status(&mut self, at: u32, id: u32, phase: u8, flags: u8) {
        let status = self.get(at, 41);
        assert_eq!(word(&status), id);
        assert_eq!((status[4], status[6]), (phase, flags));
    }
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

fn air(header: u8, pm: u8) -> [u8; 32] {
    let mut frame = [0; 32];
    frame[..4].copy_from_slice(&[header, 0x4d, 0, 0x1c]);
    frame[7] = pm;
    let sum: u16 = frame[..30].iter().copied().map(u16::from).sum();
    frame[30..].copy_from_slice(&sum.to_be_bytes());
    frame
}

#[test]
fn the_probe_cannot_start_without_the_host_marker() {
    let mut peer = Peer::boot("mb3", false);
    assert_eq!(peer.0.mem.read32(ACTION), BOOT);
    peer.0.mem.write32(PERMIT, MARKER);
    assert!(!peer.completed());
}

#[test]
fn mb3() {
    exercise("mb3", Some(1000));
}
#[test]
fn meb1() {
    exercise("meb1", None);
}
#[test]
fn mb5() {
    exercise("mb5", Some(1100));
}
#[test]
fn vb4() {
    exercise("vb4", Some(1100));
}
#[test]
fn za1() {
    exercise("za1", None);
}

fn exercise(id: &str, pulse: Option<u32>) {
    let mut peer = Peer::boot(id, true);
    let flash = FlashSnapshot::capture(&peer.0);
    let caps = peer.get(0, 40);
    assert_eq!(caps[..4], [1, if pulse.is_some() { 5 } else { 1 }, 41, 46]);
    for op in 2..=6 {
        assert!(!peer.set(0, RADIO, 43, &[1, 0, 0, 0, op, 0, 0]));
    }
    assert_eq!(peer.receive(0, &air(0x44, 20)), [20, 0]);
    assert_eq!(peer.poll(0), [1]);
    raw_exchange(&mut peer);
    interruption_and_timeout(&mut peer);
    identity_and_recovery(&mut peer, pulse);
    explicit_controls(&mut peer);
    overflow_and_replacement(&mut peer);
    flash.check(&peer.0, &[]);
    assert_eq!(peer.0.resets, 0);
    assert!(peer.0.sys.strict.errors.borrow().is_empty());
}

fn query(id: u32, payload: &[u8]) -> Vec<u8> {
    [&id.to_le_bytes()[..], &[1, 100, 0], payload].concat()
}

fn select(id: u32, offset: u32) -> Vec<u8> {
    [&id.to_le_bytes()[..], &[0], &offset.to_le_bytes()].concat()
}

fn record(records: &mut Vec<u8>, direction: u8, at: u32, data: &[u8]) {
    records.push(direction);
    records.extend_from_slice(&at.to_le_bytes());
    records.push(data.len() as u8);
    records.extend_from_slice(data);
}

fn check_pages(peer: &mut Peer, expected: &[u8]) {
    let mut offset = 0;
    while offset < expected.len() {
        let cursor = select(1, offset as u32);
        assert!(peer.set(190, LOCAL, 45, &cursor));
        let page = peer.get(190, 44);
        assert_eq!(peer.get(190, 44), page, "GET advanced the selector");
        assert_eq!(word(&page), 1);
        assert_eq!(word(&page[4..]) as usize, offset);
        assert_eq!(word(&page[8..]) as usize, expected.len());
        let end = (offset + 46).min(expected.len());
        assert_eq!(page[12] as usize, end - offset);
        assert_eq!(page[13], if end < expected.len() { 2 } else { 0 });
        assert_eq!(&page[14..], &expected[offset..end]);
        offset = end;
    }
    assert!(offset > 2 * 46);
}

fn raw_exchange(peer: &mut Peer) {
    let mut request = query(1, &[0x11, 2, 0x0b, 7, 0xdb]);
    request[5] = 150;
    assert!(!peer.set(1, RADIO, 43, &request));
    assert!(!peer.set(1, 1, 43, &request), "expired grant");
    assert!(peer.set(1, LOCAL, 43, &request));
    peer.status(1, 1, PENDING, 0);
    peer.transmit(2, &request[7..]);
    peer.status(3, 1, RECEIVING, TX);
    assert!(peer.set(4, LOCAL, 43, &request));
    assert!(!peer.set(4, LOCAL, 43, &query(1, &[0xaa])));
    assert!(!peer.set(4, LOCAL, 43, &query(2, &[0xaa])));
    assert_eq!(peer.poll(4), [1]);

    let mut full = vec![0x16, 0x35, 0x0b];
    full.extend(0..52);
    full.push(full.iter().fold(0u8, |n, b| n.wrapping_sub(*b)));
    assert_eq!(full.len(), 56);
    let mut expected = Vec::new();
    record(&mut expected, 1, 3, &request[7..]);
    // The test sends a partial answer, an invalid sum, arbitrary bytes
    // and even a valid measurement. None can drive Auto during raw RX.
    let unexpected_air = air(0x43, 230);
    for (at, data) in [
        (30, &full[..25]),
        (65, &full[25..]),
        (72, ACK),
        (80, &[0x16, 2, 0x0b, 7, 0xd7]),
        (85, &[0x16, 0x35, 0x0b]),
        (91, &[0xff, 0, 0x81, 0x42]),
        (130, &unexpected_air),
    ] {
        assert!(peer.receive(at, data).is_empty());
        record(&mut expected, 0, at, data);
    }
    assert_eq!(&peer.get(140, 42)[9..], &air(0x44, 20));
    peer.status(152, 1, RECEIVING, TX | RESPONSE);
    assert_eq!(peer.poll(153), [1]);
    peer.status(153, 1, RECOVERING, TX | RESPONSE);
    let fresh = air(0x44, 35);
    assert_eq!(peer.receive(186, &fresh), [35, 0]);
    record(&mut expected, 0, 186, &fresh);
    assert_eq!(peer.poll(186), [1]);
    peer.status(186, 1, COMPLETE, TX | RESPONSE | MEASUREMENT);
    assert!(peer.set(187, LOCAL, 43, &request));
    assert_eq!(peer.poll(187), [1], "replayed terminal request");
    assert!(!peer.set(188, RADIO, 45, &select(1, 0)));
    check_pages(peer, &expected);
}

fn interruption_and_timeout(peer: &mut Peer) {
    let bytes = [0xaa, 0x55, 0x80, 0, 0xff];
    assert!(peer.set(200, LOCAL, 43, &query(2, &bytes)));
    assert!(!peer.set(200, LOCAL, 45, &select(1, 0)));
    peer.transmit(200, &bytes);
    let abort = [2, 0, 0, 0, 1, 0, 0, 0, 0];
    assert!(!peer.set(205, RADIO, 45, &abort));
    assert!(peer.set(205, LOCAL, 45, &abort));
    assert_eq!(peer.poll(205), [1]);
    peer.status(205, 2, FAILED, TX);
    assert_eq!(peer.receive(210, &air(0x44, 18)), [18, 0]);

    let command = [0x11, 2, 0x0b, 1, 0xe1];
    assert!(peer.set(300, LOCAL, 43, &query(3, &command)));
    peer.transmit(300, &command);
    assert_eq!(peer.poll(401), [1]);
    peer.status(401, 3, RECOVERING, TX);
    assert_eq!(peer.receive(410, &air(0x44, 22)), [22, 0]);
    assert_eq!(peer.poll(410), [1]);
    peer.status(410, 3, TIMEOUT, TX | MEASUREMENT); // No reply, normal stream recovered.

    assert!(peer.set(500, 505, 43, &query(4, &bytes)));
    peer.transmit(500, &bytes);
    assert_eq!(peer.poll(505), [1]);
    peer.status(505, 4, FAILED, TX);
    assert_eq!(peer.receive(530, &air(0x44, 23)), [23, 0]);
    assert!(peer.set(600, LOCAL, 43, &query(5, &bytes)));
    // A pending update preempts the raw request even before the first byte.
    assert_eq!(peer.exchange(600, POLL, 3, RADIO, &[]), [1]);
    peer.status(600, 5, FAILED, 0);
    assert_eq!(peer.poll(610), [1]);
}

fn identity_and_recovery(peer: &mut Peer, pulse: Option<u32>) {
    let cubic = air(0x43, 100);
    for at in [800, 900, 1000] {
        assert_eq!(peer.receive(at, &cubic), [100, 0]);
    }
    peer.transmit(1000, &[0x11, 1, 0x1e, 0xd0]);
    let command = [0x11, 2, 0x0b, 7, 0xdb];
    assert!(peer.set(1002, LOCAL, 43, &query(6, &command)));
    assert_eq!(peer.poll(1002), [1], "identification owns TX");
    peer.transmit(1501, &[0x11, 1, 0x1f, 0xcf]);
    peer.transmit(2002, &[0x11, 1, 7, 0xe7]);
    peer.transmit(2503, WAKE);
    assert_eq!(peer.receive(2600, &cubic), [100, 0]);
    peer.transmit(2600, &command);
    assert!(peer.receive(2610, ACK).is_empty());
    peer.transmit(2701, WAKE);
    peer.status(2702, 6, RECOVERING, TX | RESPONSE);
    // Ignore this Wake. Only profiles with a qualified line may pulse.
    check_recovery_line(peer, 3802, pulse);
    assert_eq!(peer.receive(4999, &cubic), [100, 0]);
    assert_eq!(peer.poll(4999), [1]);
    peer.status(4999, 6, COMPLETE, TX | RESPONSE | MEASUREMENT);

    assert_eq!(
        peer.set(5000, LOCAL, 43, &[7, 0, 0, 0, 5, 0, 0]),
        pulse.is_some()
    );
    check_recovery_line(peer, 5000, pulse);
    assert_eq!(peer.receive(6150, &cubic), [100, 0]);
    assert_eq!(peer.poll(6150), [1]);
    if pulse.is_some() {
        peer.status(6150, 7, COMPLETE, MEASUREMENT);
    }
}

fn check_recovery_line(peer: &mut Peer, start: u32, pulse: Option<u32>) {
    if let Some(minimum) = pulse {
        // The driver adds one tick to cover the first truncated millisecond.
        assert_eq!(peer.poll(start), [0]);
        assert_eq!(peer.poll(start + minimum), [0]);
        assert_eq!(peer.poll(start + minimum + 1), [1]);
    } else {
        assert_eq!(peer.poll(start), [1]);
        assert_eq!(peer.poll(start + 1101), [1]);
    }
}

fn overflow_and_replacement(peer: &mut Peer) {
    // At the maximum request size and duration, drain no pages until the
    // ring wraps. The first page must signal the gap instead of hiding it.
    let mut request = query(12, &[0xa5; 41]);
    request[5..7].copy_from_slice(&60_000u16.to_le_bytes());
    assert!(peer.set(7000, LOCAL, 43, &request));
    peer.transmit(7000, &request[7..]);
    let cap = u16::from_le_bytes(peer.get(7002, 40)[4..6].try_into().unwrap());
    for i in 1..=u32::from(cap) / 66 + 1 {
        assert!(peer.receive(7002 + i * 70, &[0x55; 60]).is_empty());
    }
    // A replacement may start streaming while the operation still has
    // exclusive RX. Its packets must remain observations until recovery.
    for at in [66000, 66200, 66400] {
        assert!(peer.receive(at, &air(0x44, 44)).is_empty());
    }
    assert_eq!(&peer.get(66500, 42)[9..], &air(0x43, 115));
    peer.transmit(67001, WAKE);
    for at in [67100, 67200, 67300] {
        assert_eq!(peer.receive(at, &air(0x44, 44)), [44, 0]);
        assert_eq!(peer.poll(at), [1]);
    }
    peer.status(67300, 12, OVERFLOW, TX | RESPONSE | MEASUREMENT);
    let status = peer.get(67300, 41);
    let first = word(&status[7..]);
    assert!(first > 0);
    assert_eq!(word(&status[15..]), first);
    let page = peer.get(67300, 44);
    assert_eq!(word(&page), 12);
    assert_eq!(word(&page[4..]), first);
    assert_eq!(page[13], 3);
    assert_eq!(&peer.get(67300, 42)[9..], &air(0x44, 44));
}

fn explicit_controls(peer: &mut Peer) {
    let cubic = air(0x43, 115);
    // Wake and resume both require a fresh measurement after transmission.
    for (id, op, at) in [(8, 2, 6200), (9, 6, 6300)] {
        assert!(peer.set(at, LOCAL, 43, &[id, 0, 0, 0, op, 0, 0]));
        peer.transmit(at, WAKE);
        peer.status(at + 1, id.into(), RECOVERING, TX);
        assert_eq!(peer.receive(at + 50, &cubic), [115, 0]);
        assert_eq!(peer.poll(at + 50), [1]);
        peer.status(at + 50, id.into(), COMPLETE, TX | MEASUREMENT);
    }
    // A resync prevents the two halves from becoming a new reading.
    assert!(peer.receive(6400, &cubic[..15]).is_empty());
    assert!(peer.set(6410, LOCAL, 43, &[10, 0, 0, 0, 4, 0, 0]));
    assert_eq!(peer.poll(6410), [1]);
    assert!(peer.receive(6430, &cubic[15..]).is_empty());
    assert_eq!(peer.receive(6470, &cubic), [115, 0]);
    assert_eq!(peer.poll(6470), [1]);
    peer.status(6470, 10, COMPLETE, MEASUREMENT);

    // Explicit identification uses the same Cubic questions as detection.
    assert!(peer.set(6500, LOCAL, 43, &[11, 0, 0, 0, 3, 0, 0]));
    for (at, command, checksum, payload) in [
        (6500, 0x1e, 0xd0, &b"PM V3.01.1.01"[..]),
        (6600, 0x1f, 0xcf, &[0; 10]),
        (6700, 7, 0xe7, &[115]),
    ] {
        peer.transmit(at, &[0x11, 1, command, checksum]);
        let mut reply = vec![0x16, payload.len() as u8 + 1, command];
        reply.extend_from_slice(payload);
        reply.push(reply.iter().fold(0u8, |n, b| n.wrapping_sub(*b)));
        assert!(peer.receive(at + 50, &reply).is_empty());
    }
    peer.transmit(6800, WAKE);
    assert_eq!(peer.receive(6900, &cubic), [100, 0]);
    assert_eq!(peer.poll(6900), [1]);
    peer.status(6900, 11, COMPLETE, TX | MEASUREMENT);
}
