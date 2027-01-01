//! A synthetic companion answers get_down over the actual radio UART.
//! The separate particle UART receives a passive 1 Hz H43 stream at 12 µg/m³.
//! No fixture injects a computed coarse index or a requested motor speed.

use crate::{
    bridge,
    dialogue::{Appliance, Session},
    harness::{
        miio::reported_properties,
        unit::{MiioLink, Unit},
    },
    particle_uart::{checksum, measurement, Peer, Stack},
};

const VECTORS: &str = include_str!("../../../../docs/protocols/service-91/external-air-v1.tsv");
const SECOND_PS: u64 = 1_000_000_000_000;

pub(super) struct Companion {
    pub board: Unit,
    peer: Peer,
    session: u32,
    transaction: u32,
}

impl Companion {
    /// Each frame is independently scheduled, including during waits for
    /// UART replies. A finite stream lets the local sensor fail during Auto.
    fn boot(seconds: u64) -> (Self, Stack) {
        let mut u = Unit::silent(Default::default());
        let stack = {
            let b = &mut u.board.b;
            let start = b.elf.symbol("_stack_end").unwrap();
            let top = b.elf.symbol("_stack_start").unwrap();
            Stack::mark(&mut b.mcu, start, top)
        };
        let peer = Peer::replace(&mut u.board.b.devices, &u.board.b.pms, &[]);
        for second in 1..=seconds {
            peer.send(second * SECOND_PS, &measurement(0x43, 0x80, 12));
        }
        u.run(3500);
        u.check_startup();
        assert_eq!(
            u.ask(r#"down air_set 91 53 "010000000100000000""#),
            "result 91 53 -4004",
            "unarmed host opened an air session"
        );
        assert_eq!(u.get(91, 1), "1");
        assert_eq!(u.get(91, 2).parse::<u16>().unwrap() & 384, 384);
        u.on();
        let ids = u.ids();
        assert_eq!(u.get(ids.mode.0, ids.mode.1), "0");
        assert_eq!(u.get(ids.pm25.0, ids.pm25.1), "12");
        assert_eq!(u.get(91, 11), "-4004");
        assert_eq!(u.get(91, 15), "-4004");
        (
            Self {
                board: u,
                peer,
                session: 1,
                transaction: 0,
            },
            stack,
        )
    }

    pub fn connected() -> Self {
        let (mut link, _) = Self::boot(90);
        link.open();
        link.register(1, 0x31, "ALPSTUGA");
        link.register(2, 0x05, "4 Pro");
        link
    }

    fn open(&mut self) {
        assert_eq!(self.board.get(91, 50), r#""010818303c3f01""#);
        self.set(53, &[0]);
    }

    fn command(&self, piid: u8, tx: u32, body: &[u8]) -> String {
        let bytes = [&self.session.to_le_bytes()[..], &tx.to_le_bytes(), body].concat();
        let value: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        format!("down air_set 91 {piid} \"{value}\"")
    }

    #[track_caller]
    pub fn set(&mut self, piid: u8, body: &[u8]) {
        self.transaction += 1;
        let command = self.command(piid, self.transaction, body);
        assert_eq!(
            self.board.ask(&command),
            format!("result 91 {piid} 0"),
            "{command}"
        );
    }

    pub fn last_write(&mut self, piid: u8) -> String {
        let prefix = format!("down air_set 91 {piid} ");
        self.board
            .host()
            .sent
            .iter()
            .rev()
            .find(|(_, line)| line.starts_with(&prefix))
            .expect("request reached the UART")
            .1
            .clone()
    }

    #[track_caller]
    fn read(&mut self, piid: u8) -> Vec<u8> {
        let line = self.board.ask(&format!("down air_get 91 {piid}"));
        let header = format!("result 91 {piid} 0 ");
        let data = bridge::hex_bytes(
            line.strip_prefix(&header)
                .unwrap_or_else(|| panic!("{line}")),
        );
        assert_eq!(data[..4], self.session.to_le_bytes(), "stale session");
        assert_eq!(data[4..8], self.transaction.to_le_bytes(), "stale cursor");
        data[8..].to_vec()
    }

    pub fn register(&mut self, id: u16, caps: u8, name: &str) {
        self.set(
            51,
            &[&id.to_le_bytes()[..], &[caps], name.as_bytes()].concat(),
        );
    }

    pub fn observe(&mut self, id: u16, seq: u16, ttl_ms: u32, mask: u8, values: &[u16]) {
        let mut body = id.to_le_bytes().to_vec();
        body.extend(seq.to_le_bytes());
        body.extend(0u32.to_le_bytes());
        body.extend(ttl_ms.to_le_bytes());
        body.extend([mask, 0, 0]);
        for v in values {
            body.extend(v.to_le_bytes());
        }
        self.set(52, &body);
    }

    pub fn winner(&mut self, channel: u8, source: u16, value: i32) {
        self.set(53, &[3, 0, channel]);
        let [lo, hi] = source.to_le_bytes();
        assert_eq!(
            self.read(55),
            [&[channel, 1, lo, hi][..], &value.to_le_bytes()].concat(),
            "wrong effective reading"
        );
    }

    pub fn coarse_demand(&mut self) {
        self.demand(2, 6, 4);
    }

    /// At these steady anchors the winning demand and the curve target agree in RPM.
    #[track_caller]
    fn demand(&mut self, source: u16, channel: u8, anchor: usize) {
        let demand = self.read(56);
        let [lo, hi] = source.to_le_bytes();
        assert_eq!(demand[..4], [1, lo, hi, channel], "wrong Auto input");
        let rpm = self.board.anchors().1[anchor];
        assert_eq!(i32::from(u16::from_le_bytes([demand[4], demand[5]])), rpm);
        assert_eq!(
            self.board
                .get(91, 30)
                .trim_matches('"')
                .split(',')
                .nth(14)
                .unwrap()
                .parse::<i32>()
                .unwrap(),
            rpm
        );
    }
}

/// All five builds consume the exact companion vectors. The UART simulator
/// logs every reply, including authorization failure on an ordinary SET.
pub fn companion_vectors_keep_the_local_reading_private_to_its_sensor() {
    let (mut c, _) = Companion::boot(60);
    let began = c.board.now_ms();
    for row in VECTORS.lines() {
        let (request, response) = row.split_once('\t').unwrap();
        let first = c.board.host().sent.len();
        assert_eq!(c.board.ask(request), response, "{request}");
        assert!(c.board.host().sent[first..]
            .iter()
            .any(|(_, sent)| sent == request));
        if request.starts_with("down air_set") {
            c.transaction += 1;
        }
        if c.transaction == 6 && request.starts_with("down air_set") {
            c.coarse_demand();
            let (s, p) = c.board.ids().pm25;
            assert_eq!(c.board.get(s, p), "12");
            assert_eq!(c.board.get(91, 11), "-4004");
            assert_eq!(c.board.get(91, 15), "-4004");
        }
    }
    assert!(c.board.now_ms() - began < 30_000);
    let local = c.board.ids().pm25;
    for (id, value) in reported_properties(&c.board.host().lines) {
        assert!(!matches!(id, (91, 50..=60)), "unsolicited source traffic");
        if id == local {
            assert_ne!(value, "34", "recirculated the peer maximum");
        }
    }
    assert_eq!(c.board.resets(), 0);
}

/// A standard binding reports one cluster at a time. Two masses from
/// different endpoints cannot qualify, even when both are fresh.
pub fn split_masses_share_only_their_overlapping_lifetimes() {
    let mut c = Companion::connected();
    c.observe(1, 1, 60_000, 1, &[34]);
    c.observe(2, 1, 8_000, 4, &[80]);
    let pm10 = c.board.now_ms();
    c.set(57, &[1]);
    c.winner(2, 2, 80);
    c.set(53, &[3, 0, 6]);
    assert_eq!(c.read(55)[1], 0, "combined two different sensors");

    c.observe(2, 2, 60_000, 1, &[20]);
    c.winner(0, 1, 34);
    c.winner(6, 2, 39);
    c.coarse_demand();
    c.observe(2, 3, 60_000, 1, &[30]);
    c.winner(6, 2, 32);
    c.demand(2, 6, 3);
    c.board.run(pm10 + 8100 - c.board.now_ms());
    assert_eq!(c.read(55)[1], 0, "PM2.5 extended the life of PM10");
    c.winner(0, 1, 34);

    // Reversing the order reverses the expiry boundary too.
    c.observe(2, 4, 6_000, 1, &[20]);
    let fine = c.board.now_ms();
    c.observe(2, 5, 60_000, 4, &[80]);
    c.winner(6, 2, 39);
    c.coarse_demand();
    c.board.run(fine + 6100 - c.board.now_ms());
    assert_eq!(c.read(55)[1], 0, "PM10 extended the life of PM2.5");
    c.winner(2, 2, 80);
    assert_eq!(c.board.get(91, 15), "-4004");
    assert_eq!(c.board.resets(), 0);
}

/// PM1 and standalone PM10 remain visible even at concentrations far
/// above the Auto range. Only the participating ppb channel changes RPM.
pub fn binding_tvoc_respects_filter_selection_and_expiry() {
    let mut c = Companion::connected();
    c.register(3, 0x0e, "Air monitor");
    c.observe(1, 1, 60_000, 1, &[20]);
    c.observe(3, 1, 60_000, 0x0e, &[2000, 2000, 250]);
    c.set(57, &[1]);
    c.winner(1, 3, 2000);
    c.winner(2, 3, 2000);
    c.winner(3, 3, 250);
    assert_eq!(c.read(54)[5], 0, "peer or warm-up value appeared as local");
    c.demand(1, 0, 1);

    for (seq, ppb, anchor) in [(2, 750, 2), (3, 1000, 3), (4, 1500, 4), (5, 2000, 5)] {
        c.observe(3, seq, 60_000, 8, &[ppb]);
        c.winner(3, 3, ppb.into());
        c.demand(3, 3, anchor);
    }
    let before = c.board.clock();
    c.board.run(3000);
    assert!(c.board.clock() > before, "TVOC did not reach the motor");
    assert_ne!(c.board.get(91, 16), "2000", "exported a peer as local");
    assert_eq!(c.board.get(91, 63), "1");
    c.set(57, &[2, 0]);
    assert_eq!(c.board.get(91, 63), "0");
    c.winner(3, 3, 2000);
    c.demand(1, 0, 1);
    c.observe(3, 6, 6_000, 8, &[2000]);
    c.set(57, &[2, 1]);
    assert_eq!(c.board.get(91, 63), "1");
    c.demand(3, 3, 5);
    c.board.run(6100);
    c.demand(1, 0, 1);
    let local = c.read(54);
    assert_eq!(local[..4], [0, 3, 0, 0]);
    if c.board.id == "za1" {
        assert_eq!(local[5], 1, "native zero should be valid after warm-up");
        assert_eq!(local[8..12], 0_i32.to_le_bytes());
        c.winner(3, 0, 0);
    } else {
        assert_eq!(local[5], 0);
        assert_eq!(c.read(55)[1], 0, "peer TVOC survived its TTL");
    }
    c.winner(1, 3, 2000);
    assert_eq!(c.board.resets(), 0);
}

/// Replaying the same transaction cannot extend the pair or the fine
/// reading. Loss of the host also revokes a source whose TTL has not elapsed.
pub fn independent_expiry_and_radio_reconnection() {
    let mut c = Companion::connected();
    c.observe(1, 1, 12_000, 1, &[34]);
    c.observe(2, 1, 6_000, 5, &[20, 80]);
    let replay = c.last_write(52);
    let received = c.board.now_ms();
    c.board.run(1500);
    assert_eq!(c.board.ask(&replay), "result 91 52 0");
    c.set(57, &[1]);
    c.winner(0, 1, 34);
    c.winner(6, 2, 39);
    c.coarse_demand();
    assert_eq!(c.board.ask(&replay), "result 91 52 -4006");
    assert_eq!(
        c.board.get(91, 55),
        "-4004",
        "generic RPC disclosed effective data"
    );
    assert!(c.board.now_ms() < received + 6100);
    c.board.run(received + 6100 - c.board.now_ms());
    assert_eq!(c.read(55)[1], 0, "expired pair survived");
    c.winner(0, 1, 34);
    c.board.run(6000);
    c.winner(0, 0, 12);
    c.observe(1, 2, 60_000, 1, &[150]);
    c.winner(0, 1, 150);
    let before = c.board.clock();
    c.board.run(3000);
    assert!(
        c.board.clock() > before,
        "external Auto did not reach the motor"
    );
    c.board.host().silent = true;
    c.board.run(4200);
    c.board.host().silent = false;
    c.board.run(3000);
    assert_eq!(c.board.get(91, 1), "1");
    assert_eq!(c.read(58)[0], 0);
    c.session = 2;
    c.transaction = 0;
    c.set(53, &[0]);
    c.set(57, &[1]);
    c.winner(0, 0, 12);
    assert_eq!(c.board.ask(&replay), "result 91 52 -4006");
    assert_eq!(c.board.resets(), 0);
}

fn h44(pm25: u16, pm10: u16, selector: u8) -> [u8; 32] {
    let mut frame = measurement(0x44, 0x82, pm25);
    frame[8..10].copy_from_slice(&pm10.to_be_bytes());
    frame[10..12].copy_from_slice(&80u16.to_be_bytes());
    frame[29] = selector;
    checksum(&mut frame);
    frame
}

/// Two copies of the packed board image, each with its own MCU, sensor and
/// MIIO link. This complements the control tests with mixed motor profiles.
/// Only this synthetic peer vouches for the physical meaning of its PM10.
pub fn peers_do_not_recirculate_the_disappearing_maximum() {
    let mut left = Companion::connected();
    let (mut right, _) = Companion::boot(10);
    for second in 11..=60 {
        right.peer.send(second * SECOND_PS, &h44(20, 80, 0));
    }
    right.open();
    right.register(1, 1, "ALPSTUGA");
    right.register(2, 1, "Peer");
    right.board.run(5000);
    for source in [&mut left, &mut right] {
        source.observe(1, 1, 8000, 1, &[34]);
        source.set(57, &[1]);
    }
    for seq in 1..=2 {
        let fine = left.board.pm().parse::<u16>().unwrap();
        let other = right.board.pm().parse::<u16>().unwrap();
        let large = right.board.get(91, 11).parse::<u16>().unwrap();
        assert_eq!((fine, other, large), (12, 20, 80));
        assert_eq!(left.board.get(91, 15), "-4004");
        assert_eq!(right.board.get(91, 15), "80");
        left.observe(2, seq, 20_000, 5, &[other, large]);
        right.observe(2, seq, 20_000, 1, &[fine]);
        if seq == 1 {
            left.winner(0, 1, 34);
            right.winner(0, 1, 34);
            left.winner(6, 2, 39);
            right.winner(6, 0, 80);
            left.coarse_demand();
            let request = right.read(56);
            assert_eq!(request[..4], [1, 0, 0, 6]);
            assert_ne!(left.read(56)[4..], request[4..]);
            left.board.run(8200);
            right.board.run(8200);
        }
    }
    left.winner(0, 2, 20);
    right.winner(0, 0, 20);
    left.set(53, &[1, 2, 0]);
    left.winner(0, 0, 12);
    assert_eq!(left.board.resets() + right.board.resets(), 0);
}

/// The hot swap changes only the local half of the source table. Neither
/// the 60 µg/m³ external maximum nor its index may reappear as local data.
fn replace_sensor_during_capture(c: &mut Companion) {
    let mut link = Session {
        board: &mut c.board,
        peer: c.peer.clone(),
        pulse_ms: None,
    };
    for (selector, index) in [(0, "80"), (1, "39")] {
        let frame = h44(17, 77, selector);
        for _ in 0..3 {
            link.send(&frame);
        }
        assert_eq!(link.board.pm(), "17");
        assert_eq!(link.board.get(91, 11), "77");
        assert_eq!(link.board.get(91, 15), index);
    }

    link.peer.clear();
    let cubic = measurement(0x43, 0x81, 46);
    for _ in 0..3 {
        link.send(&cubic);
    }
    link.answer(115);
    link.send(&cubic);
    assert_eq!(link.board.pm(), "40");
    assert_eq!(link.board.get(91, 11), "-4004");
    assert_eq!(link.board.get(91, 15), "-4004");
    c.winner(0, 6, 60);
}

/// Bound stack writes and measure supervisor intervals while all slots
/// carry observations and a separate passive UART capture is in progress.
pub fn full_registry_under_capture_and_contact_load() {
    let (mut c, stack) = Companion::boot(14);
    c.open();
    c.set(57, &[1]);
    bridge::capture(&mut c.board, 1, 60_000);
    let counter = if c.board.id == "vb4" {
        0x4000_0424
    } else {
        0x4000_0824
    };
    let sys = c.board.board.b.mcu.sys.clone();
    sys.watch_writes(Some((counter, counter + 4)));
    let (start, cycles) = (c.board.board.b.mcu.ns(), c.board.board.b.mcu.stats);
    for id in 1..=8 {
        c.register(id, 0x3f, "Birou cu senzor extern 1");
        c.observe(
            id,
            u16::MAX,
            60_000,
            0x3f,
            &[id * 10, id, id * 12, id + 2, 231, 478],
        );
    }
    let full = c.command(51, c.transaction + 1, &[9, 0, 1]);
    assert_eq!(c.board.ask(&full), "result 91 51 -4004");
    c.winner(0, 8, 80);
    c.observe(8, 0, 60_000, 1, &[0]);
    c.winner(0, 7, 70);
    c.set(53, &[1, 7, 0]);
    c.register(42, 1, "Birou");
    c.set(53, &[3, 7, 0]);
    let data = c.read(54);
    assert_eq!(&data[..6], &[7, 0, 42, 0, 1, 0]);
    assert_eq!(&data[20..], b"Birou");
    c.winner(0, 6, 60);
    // Let the last scheduled H43 frame finish on the wire.
    c.board.run(14_100u64.saturating_sub(c.board.now_ms()));
    c.set(59, &[1]);
    replace_sensor_during_capture(&mut c);
    assert_eq!(bridge::get(&mut c.board, 40)[0], 1);
    let capture = bridge::status(&mut c.board, 1, 2);
    assert_eq!(bridge::word(&capture, 7), 0);
    assert!(bridge::word(&capture, 11) > 0);
    let (end, after) = (c.board.board.b.mcu.ns(), c.board.board.b.mcu.stats);
    crate::particle_uart::report_cycles(c.board.id, "cooperation", cycles, after);
    let mut feeds = vec![start];
    feeds.extend(
        sys.take_watched_writes()
            .iter()
            .map(|w| sys.p.f4.clocks.borrow().ns(w.0)),
    );
    feeds.push(end);
    sys.watch_writes(None);
    let mut gaps: Vec<_> = feeds.windows(2).map(|p| p[1] - p[0]).collect();
    assert!(gaps.len() > 100);
    gaps.sort_unstable();
    let median = gaps[gaps.len() / 2];
    let worst = *gaps.last().unwrap();
    eprintln!(
        "Cooperative Auto {}: supervisor median_ns={median} worst_ns={worst}",
        c.board.id
    );
    assert!((4_900_000..=5_100_000).contains(&median));
    assert!(worst < 20_000_000);
    assert!(c.board.clock() > 0);
    c.board.door(true);
    c.board.run(1);
    assert_eq!(c.board.clock(), 0);
    eprintln!("Cooperative Auto {}: contact gate by 1 ms", c.board.id);
    assert_eq!(c.board.resets(), 0);
    let id = c.board.id;
    stack.report(id, &c.board.board.b.mcu);
}

pub fn local_fault_and_update_override_cooperation() {
    let (mut c, _) = Companion::boot(11);
    c.open();
    c.register(1, 1, "ALPSTUGA");
    c.observe(1, 1, 60_000, 1, &[80]);
    c.set(57, &[1]);
    c.board.run(9000);
    c.winner(0, 1, 80);
    assert_ne!(c.board.get(91, 3).parse::<u32>().unwrap() & 4, 0);
    assert!(c.board.clock() > 0);
    bridge::capture(&mut c.board, 1, 60_000);
    c.set(59, &[1]);
    c.board.host().queue.push_back("down update_fw".into());
    c.board.run(if c.board.id == "meb1" { 8000 } else { 3000 });
    assert_eq!(c.board.clock(), 0);
    {
        let b = &mut c.board.board.b;
        assert_eq!(b.reset_log.len(), 1);
        assert_eq!(b.reset_log[0].1, "SYSRESETREQ");
    };
}

pub fn carbon_policy_survives_session_replacement() {
    let (mut link, _) = Companion::boot(90);
    crate::auto_policy::carbon(|request| link.board.ask(request));
}

pub fn custom_uses_the_peer_measurement_and_local_motor_range() {
    let mut link = Companion::connected();
    link.observe(1, 1, 60_000, 1, &[35]);
    link.set(57, &[1]);
    let rpm = link.board.anchors().1;
    crate::auto_policy::custom(rpm, |request| link.board.ask(request));
    assert_eq!(link.board.resets(), 0);
}
