//! Exercise the real OLED application and HostLink as two peers see them.
//! The radio sends ordinary MIIO lines. Only the sensor side injects bytes
//! and reports completed UART writes. All timestamps and data are synthetic.

use drv_pms::{Kind, Reading, encode};
use link_service::{LINE_OUT, Snapshot};
use product_inputs::Model::{self, *};
use purifier::{Appliance, DEFAULTS};
use purifier_core::{Mode, Request, Settings};

const OLED: [Model; 5] = [Mb3, Meb1, Mb5, Vb4, Za1];
const WAKE: &[u8] = &[0x43, 0x4d, 0xe4, 0, 1, 1, 0x75];
const SLEEP: &[u8] = &[0x43, 0x4d, 0xe4, 0, 0, 1, 0x74];
const VERSION: &[u8] = &[0x11, 1, 0x1e, 0xd0];
const SERIAL: &[u8] = &[0x11, 1, 0x1f, 0xcf];
const CALIBRATION: &[u8] = &[0x11, 1, 7, 0xe7];
const FIRST_CAPTURE: &str = "010000000060ea"; // ID 1, passive, 60 seconds.

struct Radio {
    app: Appliance,
    snap: Snapshot,
    now: u64,
}

impl Radio {
    fn new(model: Model) -> Self {
        let mut app = Appliance::new(model, Default::default(), 0);
        app.restore(Some(Settings {
            power: true,
            brightness: 1,
            mode: Mode::Auto,
            ..DEFAULTS
        }));
        let snap = app.control(0, 0, Default::default()).snapshot;
        Self { app, snap, now: 0 }
    }

    /// Keep polling through startup, queries and reports. The result belongs
    /// to the next get_down, including when a diagnostic operation is busy.
    fn request(&mut self, command: &str) -> String {
        let mut out = [0; LINE_OUT];
        let mut sent = false;
        for _ in 0..100 {
            let settings = self.app.settings();
            let line = self
                .app
                .link_mut()
                .poll_tx(self.now, settings, self.snap, &mut out);
            if let Some(line) = line {
                if line.starts_with(b"result ") {
                    assert!(sent);
                    self.app.receive(self.now, b"ok\r");
                    return String::from_utf8(line.to_vec()).unwrap();
                }
                if line == b"get_down\r" {
                    assert!(!sent);
                    self.app
                        .receive(self.now, format!("down {command}\r").as_bytes());
                    sent = true;
                    continue;
                }
                if line.starts_with(b"properties_changed 91 ") {
                    let report = std::str::from_utf8(line).unwrap();
                    for piid in report.split_ascii_whitespace().skip(2).step_by(3) {
                        assert!(
                            matches!(piid, "3" | "10" | "11" | "30"),
                            "unexpected report {report}"
                        );
                    }
                }
                self.app.receive(self.now, b"ok\r");
            }
            self.now += 20;
        }
        panic!("no result for {command}")
    }

    fn get(&mut self, piid: u16) -> String {
        let line = self.request(&format!("get_properties 91 {piid}"));
        line.strip_prefix(&format!("result 91 {piid} "))
            .unwrap()
            .trim_end()
            .to_owned()
    }

    fn binary(&mut self, piid: u16) -> Vec<u8> {
        let value = self.get(piid);
        let text = value
            .strip_prefix("0 \"")
            .unwrap()
            .strip_suffix('"')
            .unwrap();
        assert!(text.len() <= 120 && text.len().is_multiple_of(2));
        text.as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    fn set(&mut self, piid: u16, text: &str, code: i32) {
        assert_eq!(
            self.request(&format!("set_properties 91 {piid} \"{text}\"")),
            format!("result 91 {piid} {code}\r")
        );
    }

    fn probe(&mut self) {
        assert_eq!(self.get(1), "0 1");
        assert!(self.app.link().extended());
        let mask: u16 = self.get(2).strip_prefix("0 ").unwrap().parse().unwrap();
        assert_eq!(mask & 128, 128);
    }

    fn transmit(&mut self, packet: &[u8]) {
        let command = self.app.particle_action(self.now, true);
        assert!(command.enabled);
        assert_eq!(command.write.unwrap().bytes(), packet);
        assert!(self.app.particle_action(self.now, true).write.is_none());
        self.now += 10;
        self.app.particle_transmitted(self.now, true);
    }
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn h44() -> [u8; 32] {
    let mut words = [0; 13];
    words[1..4].copy_from_slice(&[20, 80, 8]);
    words[12] = 1;
    encode(Reading::from_words(Kind::H44, words))
}

#[test]
fn the_radio_never_grants_itself_active_access() {
    for model in OLED {
        let mut r = Radio::new(model);
        r.set(43, "0100000001dc0511011ed0", -4005);
        r.probe();
        let caps = r.binary(40);
        let pulse = matches!(model, Mb3 | Mb5 | Vb4);
        assert_eq!(
            caps,
            [1, if pulse { 5 } else { 1 }, 41, 46, 0, 16, 0, 0, 0, 0],
            "{model:?}"
        );
        assert_eq!(r.binary(42), [0; 41]);
        for command in ["11011ed0", "11020b07db", "11020b01e1", "434de400010175"] {
            r.set(43, &format!("0100000001dc05{command}"), -4005);
        }
        for op in 2..=6 {
            r.set(43, &format!("01000000{op:02x}0000"), -4005);
        }
        let mixed =
            format!("set_properties 91 43 \"{FIRST_CAPTURE}\" 91 45 \"010000000000000000\"");
        assert_eq!(r.request(&mixed), "result 91 43 -4005 91 45 -4005\r");
        assert_eq!(
            r.request("get_properties 91 1 91 44"),
            "result 91 1 0 1 91 44 -4004\r"
        );
        r.set(40, "00", -4002);
        r.set(43, &"ab".repeat(49), -4005);
        assert_eq!(r.get(43), "-4004");
        assert_eq!(r.get(45), "-4004");
        assert_eq!(r.binary(41), [0; 23]);
        assert!(r.app.particle_action(r.now, true).write.is_none());
    }
}

#[test]
fn passive_fragments_stay_with_the_request_until_a_new_capture() {
    for model in OLED {
        let mut r = Radio::new(model);
        r.probe();
        r.set(43, FIRST_CAPTURE, 0);
        let start = r.now;
        let frame = h44();
        for (i, &byte) in frame.iter().enumerate() {
            r.app.particle_byte(start + i as u64, byte);
        }
        let mut bad = frame;
        bad[31] ^= 1;
        r.app.particle_batch(start + 100, &bad);
        r.app.particle_batch(start + 110, &[0x43, 0x4d]);
        r.app.particle_gap(start + 120, 3);
        r.now = start + 130;
        r.snap = r.app.control(r.now, 0, Default::default()).snapshot;
        assert_eq!(r.snap.pm25, Some(20));
        let raw = r.binary(42);
        assert_eq!(raw[0], 1);
        assert_eq!(word(&raw, 1), 1);
        assert_eq!(u64::from(word(&raw, 5)), start + 31);
        assert_eq!(raw[9..], frame);
        assert_eq!(r.get(11), "0 80");
        assert_eq!(r.get(15), "0 39");
        let status = r.binary(41);
        assert_eq!(status[..7], [1, 0, 0, 0, 2, 0, 6]);
        assert_eq!(word(&status, 11), 91); // Two full records, two bytes, one control code.
        assert_eq!(u64::from(word(&status, 19)), start + 60_000 - r.now);
        let page = r.binary(44);
        assert_eq!(page.len(), 60);
        assert_eq!(&page[..14], &[1, 0, 0, 0, 0, 0, 0, 0, 91, 0, 0, 0, 46, 2]);
        assert_eq!(page[14], 0);
        assert_eq!(u64::from(word(&page, 15)), start + 31);
        assert_eq!(page[19], 32);
        assert_eq!(&page[20..52], &frame);
        r.set(43, FIRST_CAPTURE, 0);
        r.set(43, "0100000000e803", -4005);
        r.set(45, "02000000002e000000", -4005);
        assert_eq!(r.binary(44), page);
        r.set(45, "01000000002e000000", 0);
        let tail = r.binary(44);
        assert_eq!(&tail[..14], &[1, 0, 0, 0, 46, 0, 0, 0, 91, 0, 0, 0, 45, 0]);
        let records = [&page[14..], &tail[14..]].concat();
        assert_eq!(records[44..76], bad);
        assert_eq!(records[82..84], [0x43, 0x4d]);
        assert_eq!((records[84], records[90]), (2, 4));
        let stats = r.binary(46);
        assert_eq!(word(&stats, 4), 1);
        assert_eq!(word(&stats, 16), 1);
        assert_eq!(word(&stats, 32), 3);
        assert_eq!(u64::from(word(&stats, 28)), r.now - start - 31);
        assert_eq!(r.binary(42), raw);
        r.now = start + 60_000;
        r.snap = r.app.control(r.now, 0, Default::default()).snapshot;
        assert_eq!(r.snap.pm25, None);
        assert_eq!(r.binary(41)[4], 3);
        r.set(43, FIRST_CAPTURE, 0);
        assert_eq!(r.binary(44), tail);
        r.set(43, "0200000000e803", 0);
        assert_eq!(r.binary(44), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        r.set(43, FIRST_CAPTURE, -4005);
        r.set(45, "020000000100000000", 0);
        r.app.particle_action(r.now, true);
        assert_eq!(r.binary(41)[4], 6);
    }
}

fn h43(version: u8) -> [u8; 32] {
    let mut words = [0; 13];
    words[1] = 100;
    words[4] = 100;
    words[12] = u16::from(version) << 8;
    encode(Reading::from_words(Kind::H43, words))
}

fn answer(cmd: u8, payload: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x16, 1 + payload.len() as u8, cmd];
    bytes.extend_from_slice(payload);
    let sum = bytes.iter().copied().fold(0u8, u8::wrapping_add);
    bytes.push(sum.wrapping_neg());
    bytes
}

#[test]
fn active_identification_is_observable_but_only_measurements_refresh_air() {
    for model in OLED {
        let mut r = Radio::new(model);
        r.probe();
        r.set(43, FIRST_CAPTURE, 0);
        let at = r.now + 50;
        r.app.particle_batch(at, &h43(0x80));
        let first = r.app.particle_snapshot();
        assert_eq!(first.fine, Some((at, 100)));
        assert_eq!(first.extra.serial, None);
        r.now = at + 1;
        for (request, payload) in [
            (VERSION, &b"PM V3.01.1.01"[..]),
            (SERIAL, &[0, 1, 0, 2, 0, 3, 0, 4, 0, 5][..]),
            (CALIBRATION, &[115][..]),
        ] {
            r.transmit(request);
            r.now += 20;
            r.app.particle_batch(r.now, &answer(request[2], payload));
            let reading = r.app.particle_snapshot();
            assert!(reading.fine.is_none());
            r.snap.particles = reading.extra;
        }
        r.transmit(WAKE);
        let page = r.binary(44);
        // The RX record occupies 38 bytes. The next record is a completed
        // four-byte TX, split across the fragment boundary.
        assert_eq!(page[52], 1);
        assert_eq!(page[57], 4);
        assert_eq!(&page[58..], &VERSION[..2]);
        assert_eq!(r.get(13), "0 \"00010002000300040005\"");
        assert_eq!(r.get(14), "0 \"H43\"");
        let raw = r.binary(42);
        assert_eq!(word(&raw, 1), 1);
        assert_eq!(u64::from(word(&raw, 5)), at);
        assert_eq!(raw[9..], h43(0x80));
        r.now += 1;
        r.app.particle_batch(r.now, &h43(0x80));
        r.snap = r.app.control(r.now, 0, Default::default()).snapshot;
        assert_eq!(r.snap.pm25, Some(86), "{model:?}");
        assert_eq!(r.binary(46)[40], 4);
        assert_eq!(r.binary(42)[9..], h43(0x80));
        for piid in [10, 11, 12, 15] {
            assert_eq!(r.get(piid), "-4004");
        }

        // A new version behind the same header immediately hides the old
        // serial and cannot inherit the prior calibration. Three frames
        // confirm the replacement and schedule the next version request.
        for n in 1..=3 {
            r.now += 50;
            r.app.particle_batch(r.now, &h43(0x81));
            let decision = r.app.control(r.now, 0, Default::default());
            assert_eq!(decision.snapshot.pm25, Some(100));
            assert_eq!(decision.snapshot.particles.serial, None);
            assert_eq!(
                decision.outputs.ask.as_ref().map(|p| p.bytes()),
                (n == 3).then_some(VERSION)
            );
            r.snap = decision.snapshot;
            if n == 1 {
                assert_eq!(r.get(13), "-4004");
            }
        }
        assert_eq!(r.binary(42)[9..], h43(0x81));
    }
}

#[test]
fn silence_after_wake_only_pulses_qualified_lines_then_allows_passive_return() {
    for (model, pulse_ms) in [(Mb3, 1000), (Meb1, 0), (Mb5, 1100), (Vb4, 1100), (Za1, 0)] {
        let mut r = Radio::new(model);
        r.probe();
        r.set(43, FIRST_CAPTURE, 0);
        r.app.particle_batch(r.now, &h43(0x80));
        let first = r.now;
        for request in [VERSION, SERIAL, CALIBRATION] {
            r.transmit(request);
            r.now += 500;
        }
        r.transmit(WAKE);
        let wake = r.now;
        assert_eq!(r.binary(46)[40], 2);
        let waiting = r.app.particle_action(wake + 1099, true);
        assert!(waiting.enabled && waiting.write.is_none());
        let start = wake + 1100;
        let action = r.app.particle_action(start, true);
        assert_eq!(action.enabled, pulse_ms == 0);
        assert!(action.write.is_none());
        if pulse_ms > 0 {
            // The first truncated tick may be partial. Keep the line low
            // through the nominal boundary and release on the next tick.
            assert!(!r.app.particle_action(start + pulse_ms, true).enabled);
            assert!(r.app.particle_action(start + pulse_ms + 1, true).enabled);
        }
        r.now = first + 6000;
        let silent = r.app.particle_action(r.now, true);
        assert!(silent.enabled && silent.write.is_none());
        let stats = r.binary(46);
        assert_eq!(stats[40], 5);
        assert!(word(&stats, 28) >= 6000);
        assert_eq!(r.get(13), "-4004");
        r.app.particle_batch(r.now, &h43(0x80));
        assert_eq!(r.app.particle_snapshot().fine, Some((r.now, 100)));
        assert!(r.app.particle_action(r.now, true).write.is_none());
        assert_eq!(r.binary(46)[40], 4);
    }
}

#[test]
fn passive_monitor_preserves_power_policy_and_sleep_wake_order() {
    for model in OLED {
        let mut r = Radio::new(model);
        r.probe();
        r.set(43, FIRST_CAPTURE, 0);
        r.app.particle_batch(r.now, &h43(0x80));
        for question in [VERSION, SERIAL, CALIBRATION] {
            r.transmit(question);
            r.now += 500;
        }
        r.transmit(WAKE);
        r.app.particle_batch(r.now + 1, &h43(0x80));
        r.app
            .controller_mut()
            .apply(Request::SetPower(false))
            .unwrap();
        r.now += 10;
        // The 3H runtime keeps the particle line awake independently of
        // the power setting. The other four use the panel power schedule.
        if model == Mb3 {
            let on = r.app.particle_action(r.now, true);
            assert!(on.enabled && on.write.is_none());
            assert_eq!(r.binary(46)[40], 4);
        } else {
            let lag = match model {
                Meb1 => 0,
                Za1 => 2000,
                _ => 1000,
            };
            if lag > 0 {
                let on = r.app.control(r.now, 0, Default::default()).outputs;
                assert!(on.sensor && on.ask.is_none());
                r.now += lag;
            }
            let sleep = r.app.control(r.now, 0, Default::default()).outputs;
            assert!(sleep.sensor, "line must stay high until Sleep is written");
            assert_eq!(sleep.ask.unwrap().bytes(), SLEEP);
            r.now += 10;
            r.app.particle_transmitted(r.now, true);
            assert!(!r.app.control(r.now, 0, Default::default()).outputs.sensor);
            assert_eq!(r.binary(46)[40], 6);
        }
        r.app
            .controller_mut()
            .apply(Request::SetPower(true))
            .unwrap();
        r.now += 10;
        if model == Mb3 {
            assert!(r.app.particle_action(r.now, true).write.is_none());
        } else {
            let wake = r.app.control(r.now, 0, Default::default()).outputs;
            assert!(wake.sensor);
            assert_eq!(wake.ask.unwrap().bytes(), WAKE);
            r.now += 10;
            r.app.particle_transmitted(r.now, true);
            assert_eq!(r.binary(46)[40], 2);
        }
        r.app.particle_batch(r.now + 1, &h43(0x80));
        r.now += 10;
        assert_eq!(r.binary(46)[40], 4);
    }
}

#[test]
fn explicit_reidentification_hides_the_serial_even_without_further_rx() {
    for model in OLED {
        let mut r = Radio::new(model);
        r.app.particle_batch(r.now, &h43(0x80));
        for (request, payload) in [
            (VERSION, &b"PM V3.01.1.01"[..]),
            (SERIAL, &[0, 1, 0, 2, 0, 3, 0, 4, 0, 5][..]),
            (CALIBRATION, &[115][..]),
        ] {
            r.transmit(request);
            r.now += 20;
            r.app.particle_batch(r.now, &answer(request[2], payload));
        }
        r.transmit(WAKE);
        r.now += 30;
        r.app.particle_batch(r.now, &h43(0x80));
        assert_eq!(
            r.app.particle_snapshot().extra.serial,
            Some([1, 2, 3, 4, 5])
        );
        let origin = particle_diagnostics::Origin::AuthorizedLocal {
            until_ms: r.now + 5000,
        };
        assert!(r.app.link_mut().particles.as_mut().unwrap().write(
            r.now,
            origin,
            43,
            &[1, 0, 0, 0, 3, 0, 0]
        ));
        r.transmit(VERSION);
        assert_eq!(r.app.particle_snapshot().extra.serial, None);
    }
}
