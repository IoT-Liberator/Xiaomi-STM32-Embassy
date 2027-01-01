//! Companion vectors through the MIIO parser, link and controller.
#[path = "support/radio.rs"]
mod radio;
use drv_pms::{Kind, Reading, encode};
use external_air::{Channel, Sources, State};
const MB3: purifier_profiles::BufferedModel = purifier_profiles::Model::Mb3.expect_buffered();
const VB4: purifier_profiles::BufferedModel = purifier_profiles::Model::Vb4.expect_buffered();
use radio::{OLED, Radio};
const TRACE: &str = include_str!("../../../../docs/protocols/service-91/external-air-v1.tsv");

fn hex(bytes: &[u8]) -> String {
    use core::fmt::Write;
    let mut s = String::new();
    for byte in bytes {
        write!(s, "{byte:02x}").unwrap();
    }
    s
}
fn packet(session: u32, txn: u32, body: &[u8]) -> String {
    hex(&[&session.to_le_bytes()[..], &txn.to_le_bytes(), body].concat())
}
fn fine(id: u16, seq: u16, ms: u32, value: u16) -> Vec<u8> {
    [
        &id.to_le_bytes()[..],
        &seq.to_le_bytes(),
        &[0; 4],
        &ms.to_le_bytes(),
        &[1, 0, 0],
        &value.to_le_bytes(),
    ]
    .concat()
}
impl Radio {
    fn sources(&self) -> &Sources {
        self.app.link().air.as_ref().unwrap()
    }
    fn pass(&mut self) {
        self.snap = self.app.control(self.now, 0, Default::default()).snapshot;
    }
    fn local(&mut self, pm: u16) {
        let mut words = [0; 13];
        words[1] = pm;
        self.app
            .particle_batch(self.now, &encode(Reading::from_words(Kind::H43, words)));
        self.pass();
    }
    fn write(&mut self, piid: u16, txn: u32, body: &[u8], code: i32) {
        self.raw(piid, &packet(1, txn, body), code);
    }
    fn raw(&mut self, piid: u16, data: &str, code: i32) {
        assert_eq!(
            self.request(&format!("air_set 91 {piid} \"{data}\"")),
            format!("result 91 {piid} {code}\r")
        );
        self.pass();
    }
    fn read(&mut self, piid: u16) -> Vec<u8> {
        let result = self.request(&format!("air_get 91 {piid}"));
        let text = result
            .strip_prefix(&format!("result 91 {piid} 0 \""))
            .unwrap()
            .strip_suffix("\"\r")
            .unwrap();
        assert!(text.len() <= 120 && text.len().is_multiple_of(2));
        text.as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u8::from_str_radix(core::str::from_utf8(p).unwrap(), 16).unwrap())
            .collect()
    }
    fn start(&mut self) {
        self.probe();
        assert_eq!(
            self.get(2)
                .strip_prefix("0 ")
                .unwrap()
                .parse::<u16>()
                .unwrap()
                & 256,
            256
        );
        self.write(53, 1, &[0], 0);
    }
    fn probe(&mut self) {
        assert_eq!(self.get(1), "0 1");
    }
}
#[test]
fn shared_companion_trace_preserves_local_measurements() {
    for profile in OLED {
        let mut r = Radio::new(profile);
        r.probe();
        for (i, line) in TRACE.lines().enumerate() {
            r.local(12);
            let (send, expect) = line.split_once('\t').unwrap();
            let reply = r.request(send.strip_prefix("down ").unwrap());
            assert_eq!(reply, format!("{expect}\r"), "{profile:?} row {}", i + 1);
            r.pass();
            assert_eq!(r.snap.pm25, Some(12));
            assert_eq!(r.app.link().model_state.coarse, None);
            assert_eq!(r.snap.particles.pm10, None);
            if i == 7 {
                let w = r.sources().effective(Channel::Pm25, r.now).unwrap();
                assert_eq!((w.id, w.value), (1, 34));
                let c = r.sources().effective(Channel::Coarse, r.now).unwrap();
                assert_eq!((c.id, c.value), (2, 39));
            }
        }
        assert!(!r.sources().enabled());
        assert_eq!(r.sources().slot(0), None);
    }
}

#[test]
fn private_verb_and_negotiation_are_both_required() {
    for profile in OLED {
        let mut r = Radio::new(profile);
        r.write(53, 1, &[0], -4004);
        assert_eq!(r.get(50), "-4004");
        r.start();
        assert_eq!(r.get(58), "-4004");
        assert_eq!(
            r.request(&format!("set_properties 91 57 \"{}\"", packet(1, 2, &[1]))),
            "result 91 57 -4004\r"
        );
        assert!(!r.sources().enabled());
        r.write(57, 2, &[1], 0);
        assert!(r.sources().enabled());
        r.write(57, 2, &[0], -4006);
        assert_eq!(r.read(58)[8..10], [1, 1]);
        for piid in [54, 55, 56] {
            assert_eq!(r.get(piid), "-4004");
        }
        r.now += miio_device::PEER_LOST_MS + 1;
        r.probe();
        assert!(!r.sources().enabled());
        r.write(53, 1, &[0], -4006);
        r.raw(53, &packet(2, 1, &[0]), 0);
        r.write(57, 3, &[1], -4006);
        assert_eq!(r.read(58)[0..4], 2u32.to_le_bytes());
    }
}

#[test]
fn full_name_and_atomic_observations_reject_stale_pages_and_partial_data() {
    let mut r = Radio::new(MB3);
    r.start();
    let mut source = vec![7, 0, 63];
    source.extend_from_slice("Țară".as_bytes());
    source.resize(27, b'x');
    r.write(51, 2, &source, 0);
    source.push(b'y');
    r.write(51, 3, &source, -4005);
    r.raw(51, &"ab".repeat(49), -4005);
    r.raw(51, &"ab".repeat(48), -4006);
    r.raw(51, "01020", -4005);
    r.raw(51, "xx", -4005);
    r.write(51, 3, &[7, 0, 1, 13], -4005);
    r.write(51, 3, &[7, 0, 1, 0xff], -4005);
    r.write(53, 3, &[3, 1, 0], 0);
    let initial = r.read(54);
    assert_eq!(initial.len(), 52);
    assert_eq!(&initial[28..], &source[3..27]);
    let data = fine(7, u16::MAX, 9000, 0);
    r.write(52, 4, &data, 0);
    let acquired = r.now;
    r.write(52, 4, &data, 0);
    let current = r.read(54);
    assert_ne!(&initial[..8], &current[..8]);
    assert_eq!(current[13], State::Valid as u8);
    assert_eq!(&current[16..20], &[0; 4]);
    assert_eq!(
        u32::from_le_bytes(current[20..24].try_into().unwrap()),
        (r.now - acquired) as u32
    );
    r.write(52, 5, &data, -4006);
    r.write(52, 5, &fine(7, 0, 3000, 0), 0);
    let mut malformed = fine(7, 1, 5000, 44);
    malformed[12] = 5;
    r.write(52, 6, &malformed, -4005);
    malformed[12] = 64;
    r.write(52, 6, &malformed, -4005);
    malformed[12] = 1;
    malformed[13] = 1;
    r.write(52, 6, &malformed, -4005);
    assert_eq!(r.sources().reading(7, Channel::Pm25, r.now).seq, 0);
    r.write(53, 6, &[1, 7, 0], 0);
    assert_eq!(r.request("air_get 91 54"), "result 91 54 -4004\r");
    r.write(51, 7, &[8, 0, 1], 0);
    let fresh = r.read(54);
    assert_eq!(fresh[10], 8);
    assert_eq!(fresh[13], State::Missing as u8);
    assert_eq!(fresh.len(), 28);
}

#[test]
fn the_two_purifiers_export_only_their_own_readings_when_the_third_source_leaves() {
    let (mut h, mut pro) = (Radio::new(MB3), Radio::new(VB4));
    for r in [&mut h, &mut pro] {
        r.start();
        r.write(51, 2, &[1, 0, 1, b'P'], 0);
        r.write(51, 3, &[2, 0, 1, b'A'], 0);
        r.write(57, 4, &[1], 0);
    }
    h.local(12);
    pro.local(20);
    for seq in 0..6u16 {
        let local_h = h.snap.pm25.unwrap();
        let local_pro = pro.snap.pm25.unwrap();
        let tx = 5 + u32::from(seq) * 2;
        h.write(52, tx, &fine(1, seq, 3000, local_pro), 0);
        pro.write(52, tx, &fine(1, seq, 3000, local_h), 0);
        if seq == 0 {
            for r in [&mut h, &mut pro] {
                r.write(52, tx + 1, &fine(2, 1, 700, 34), 0);
                assert_eq!(
                    r.sources().effective(Channel::Pm25, r.now).unwrap().value,
                    34
                );
            }
            assert_ne!(
                h.sources().dominant().unwrap().rpm,
                pro.sources().dominant().unwrap().rpm
            );
        }
        assert_eq!((h.snap.pm25, pro.snap.pm25), (Some(12), Some(20)));
    }
    for r in [&mut h, &mut pro] {
        assert_eq!(
            r.sources().reading(2, Channel::Pm25, r.now).state,
            State::Expired
        );
        assert_eq!(
            r.sources().effective(Channel::Pm25, r.now).unwrap().value,
            20
        );
    }
    h.write(53, 21, &[1, 1, 0], 0);
    assert_eq!(
        h.sources().effective(Channel::Pm25, h.now).unwrap().value,
        12
    );
}

#[test]
fn eighth_source_is_available_and_an_extra_registration_never_replaces_one() {
    let mut r = Radio::new(VB4);
    r.start();
    for id in 1..=8u8 {
        r.write(51, u32::from(id) + 1, &[id, 0, 1, b'X'], 0);
    }
    r.write(51, 10, &[9, 0, 1, b'X'], -4004);
    r.write(53, 11, &[3, 8, 0], 0);
    assert_eq!(r.read(54)[10], 8);
    r.write(52, 12, &fine(8, 1, 20_000, 100), 0);
    r.write(57, 13, &[1], 0);
    r.now += 15_000;
    r.pass();
    assert!(r.snap.pm_fault);
    assert_eq!(r.snap.pm25, None);
    assert_eq!(
        r.sources().effective(Channel::Pm25, r.now).unwrap().value,
        100
    );
    // Loss of the host invalidates the authorized session at the next poll.
    r.probe();
    assert_eq!(r.sources().slot(7), None);
    assert_eq!(r.sources().effective(Channel::Pm25, r.now), None);
}

#[test]
fn reprobe_in_the_poll_that_loses_the_peer_cannot_revive_a_session() {
    for profile in OLED {
        let mut r = Radio::new(profile);
        r.start();
        r.write(57, 2, &[1], 0);
        let mut out = [0; link_service::LINE_OUT];
        let settings = r.app.settings();
        let poll = r
            .app
            .link_mut()
            .poll_tx(r.now + 2200, settings, r.snap, &mut out);
        assert_eq!(poll, Some(&b"get_down\r"[..]), "{profile:?}");
        r.now += miio_device::PEER_LOST_MS;
        r.app.receive(r.now, b"down get_properties 91 1\r");
        assert!(!r.app.link().extended());
        assert!(!r.sources().enabled(), "{profile:?}");
        assert!(matches!(
            r.app.link_mut().take_qr(),
            Some(link_service::QrRequest::Hide)
        ));
        assert_eq!(r.app.link_mut().take_identify(), Some(0));
        assert_eq!(
            r.app.link_mut().poll_tx(r.now, settings, r.snap, &mut out),
            Some(&b"result 91 1 0 1\r"[..])
        );
        assert!(r.app.link().extended());
        assert!(!r.sources().enabled(), "{profile:?}");
        r.app.receive(r.now, b"ok\r");
        assert_eq!(r.read(58)[8..10], [0, 0]);
        r.write(53, 1, &[0], -4006);
    }
}

#[test]
fn panel_resets_discard_sources_before_the_radio_restarts() {
    for profile in OLED {
        for factory in [true, false] {
            let mut r = Radio::new(profile);
            r.start();
            r.write(51, 2, &[7, 0, 1, b'A'], 0);
            r.write(52, 3, &fine(7, 1, 60000, 200), 0);
            r.write(57, 4, &[1], 0);
            assert!(r.sources().enabled());
            if factory {
                r.app.factory_reset();
            } else {
                r.app.link_mut().request_restore();
            }
            assert!(!r.sources().enabled());
            assert_eq!(r.sources().slot(0), None);
            assert_eq!(r.read(58)[8..10], [0, 0]);
            r.write(53, 1, &[0], -4006);
            r.raw(53, &packet(2, 1, &[0]), 0);
            assert_eq!(r.sources().slot(0), None);
        }
    }
}

#[test]
fn private_write_errors_count_even_for_read_only_properties() {
    let mut r = Radio::new(MB3);
    r.start();
    r.write(54, 2, &[], -4002);
    let status = r.read(58);
    assert_eq!(status[12..16], 1u32.to_le_bytes());
    assert_eq!(status[16..20], (-4002i32).to_le_bytes());
}

#[test]
fn h44_publication_preserves_acquisition_time_and_never_claims_pm10_mass() {
    for profile in OLED {
        let mut r = Radio::new(profile);
        r.start();
        for (selector, index, at, now, pm) in [(0, 8, 100, 800, 20), (1, 39, 1300, 1700, 20)] {
            let mut words = [0; 13];
            words[1..4].copy_from_slice(&[pm, 80, 8]);
            words[12] = selector;
            let frame = Reading::from_words(Kind::H44, words);
            assert_eq!(frame.physical_pm10(), None);
            assert_eq!(frame.compatibility_pm10(), Some(80));
            r.app.particle_batch(at, &encode(frame));
            r.now = now;
            r.pass();

            assert_eq!(r.snap.pm25, Some(pm));
            assert_eq!(r.app.link().model_state.coarse, Some(index));
            let sources = r.sources();
            for (channel, value) in [
                (Channel::Pm25, i32::from(pm)),
                (Channel::Coarse, i32::from(index)),
            ] {
                let reading = sources.reading(0, channel, now);
                assert_eq!(reading.valid(), Some(value));
                assert_eq!(reading.age_ms, (now - at) as u32);
                assert_eq!(sources.effective(channel, at + 4999).unwrap().value, value);
                assert_eq!(sources.effective(channel, at + 5000), None);
            }
            assert_eq!(sources.reading(0, Channel::Pm10, now).valid(), None);
            assert_eq!(sources.effective(Channel::Pm10, now), None);
        }
    }
}
