//! Service 91 on the device side (`docs/protocols/service-91/README.md` §2, §3, §6): the probe that turns it on,
//! the value formats, the reports of their own, and the commissioning request.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unreadable_literal
)]

mod common;

use miio_device::{
    COMMISSION_TRIES, CommissioningAnswer, Device, DeviceState, LastStop, PEER_LOST_MS, POLL_MS,
    REPLY_MS, Service91, capabilities,
};

fn view() -> DeviceState {
    DeviceState {
        power: true,
        service91: Service91 {
            last_stop: LastStop {
                cause: 3,
                note: Some((7, 1)),
            },
            capabilities: capabilities::PAIRING_CODE | capabilities::CURVES,
            faults: 0,
            image: Some((171_728, 0x0a1b_2c3d)),
            version: (0, 1, 0, 0x2a),
            uid: Some([
                0x00, 0x1f, 0x00, 0x3a, 0x34, 0x32, 0x51, 0x0d, 0x32, 0x33, 0x38, 0x31,
            ]),
            particles: miio_device::ParticleWords {
                pm1: Some(7),
                coarse: Some(39),
                ..Default::default()
            },
            sensor_serial: Some([0x0102, 0x0304, 0xa0b0, 0x0000, 0xffff]),
            sensor_kind: Some(0x44),
            tvoc_ppb: None,
            estimated_tvoc_ppb: None,
            filter_has_carbon: None,
            curve: Some([
                Some(1),
                Some(0),
                Some(8),
                Some(1),
                Some(1),
                Some(3),
                Some(100),
                Some(0),
                Some(5),
                Some(1),
                Some(100),
                Some(0),
                Some(5),
                Some(123),
                Some(640),
                Some(640),
            ]),
        },
        ..common::view()
    }
}

fn pull(device: &mut Device, now: u64, view: &DeviceState) -> String {
    let mut out = [0u8; 512];
    let n = device.poll_tx(now, view, &mut out);
    String::from_utf8(out[..n].to_vec()).unwrap()
}

/// Identity lines and the first command poll, acknowledged; returns the time.
fn ready(device: &mut Device, view: &DeviceState) -> u64 {
    common::ready(device, view);
    device.push(3, b"down none\r");
    4
}

/// Ask with `get_properties` at the next poll and return the result line.
fn get(device: &mut Device, view: &DeviceState, now: u64, ids: &str) -> String {
    assert_eq!(pull(device, now, view), "get_down\r");
    device.push(now, format!("down get_properties {ids}\r").as_bytes());
    let line = pull(device, now, view);
    device.push(now, b"ok\r");
    line
}

#[test]
fn an_original_host_never_sees_service_91() {
    let view = view();
    let mut device = common::device();
    let mut now = ready(&mut device, &view);
    for _ in 0..50 {
        now += POLL_MS;
        assert_eq!(pull(&mut device, now, &view), "get_down\r");
        device.push(now, b"down none\r");
        loop {
            let line = pull(&mut device, now, &view);
            if line.is_empty() {
                break;
            }
            assert!(!line.contains(" 91 "), "an original host was sent {line}");
            device.push(now, b"ok\r");
        }
    }
    assert!(!device.extended());
}

#[test]
fn reading_the_version_turns_service_91_on_and_answers_1() {
    let view = view();
    let mut device = common::device();
    let now = ready(&mut device, &view) + POLL_MS;
    assert_eq!(get(&mut device, &view, now, "91 1"), "result 91 1 0 1\r");
    assert!(device.extended());
}

#[test]
fn values_of_service_91_are_written_as_documented() {
    let view = view();
    let mut device = common::device();
    let now = ready(&mut device, &view) + POLL_MS;
    let line = get(
        &mut device,
        &view,
        now,
        "91 2 91 3 91 4 91 5 91 6 91 10 91 11 91 12 91 13 91 14",
    );
    assert_eq!(
        line,
        "result 91 2 0 3 91 3 0 0 91 4 0 \"171728,0a1b2c3d\" 91 5 0 \"0.1.0+0000002a\" \
         91 6 0 \"001f003a3432510d32333831\" 91 10 0 7 91 11 -4004 91 12 -4004 \
         91 13 0 \"01020304a0b00000ffff\" 91 14 0 \"H44\"\r"
    );
    let next = device.next_deadline_ms();
    let line = get(&mut device, &view, next, "91 30 91 20 91 8 91 31 91 15");
    assert_eq!(
        line,
        "result 91 30 0 \"1,0,8,1,1,3,100,0,5,1,100,0,5,123,640,640\" 91 20 -4004 91 8 -4001 \
         91 31 -4004 91 15 0 39\r"
    );
}

#[test]
fn reports_of_service_91_go_on_their_own_line_once_the_host_is_extended() {
    let mut view = view();
    let mut device = common::device();
    let mut now = ready(&mut device, &view);
    assert_eq!(pull(&mut device, now, &view), "");
    now += POLL_MS;
    get(&mut device, &view, now, "91 1");
    let snapshot = pull(&mut device, now, &view);
    assert!(snapshot.starts_with("properties_changed 2 2 true "));
    assert!(!snapshot.contains(" 91 "));
    device.push(now, b"ok\r");
    now += POLL_MS;
    assert_eq!(pull(&mut device, now, &view), "get_down\r");
    device.push(now, b"down none\r");
    let line = pull(&mut device, now, &view);
    assert_eq!(
        line,
        "properties_changed 91 3 0 91 10 7 91 30 \"1,0,8,1,1,3,100,0,5,1,100,0,5,123,640,640\"\r"
    );
    device.push(now, b"ok\r");
    // A running value alone does not report the curve; PM1.0 reports only itself.
    view.service91.curve.as_mut().unwrap()[14] = Some(700);
    view.service91.particles.pm1 = Some(9);
    view.pm25 = Some(12);
    now += POLL_MS;
    assert_eq!(pull(&mut device, now, &view), "get_down\r");
    device.push(now, b"down none\r");
    assert_eq!(
        pull(&mut device, now, &view),
        "properties_changed 91 10 9\r"
    );
    device.push(now, b"ok\r");
    // The stock line never carries service 91.
    view.power = false;
    now += POLL_MS;
    assert_eq!(pull(&mut device, now, &view), "get_down\r");
    device.push(now, b"down none\r");
    let stock = pull(&mut device, now, &view);
    assert!(stock.starts_with("properties_changed 2 2 false"));
    assert!(!stock.contains(" 91 "));
    device.push(now, b"ok\r");
    // An accepted 91:31 owes the curve, also unchanged.
    device.owe_curve_report();
    now += POLL_MS;
    assert_eq!(pull(&mut device, now, &view), "get_down\r");
    device.push(now, b"down none\r");
    assert_eq!(
        pull(&mut device, now, &view),
        "properties_changed 91 30 \"1,0,8,1,1,3,100,0,5,1,100,0,5,123,700,640\"\r"
    );
}

#[test]
fn a_host_silent_for_three_seconds_is_no_longer_extended() {
    let view = view();
    let mut device = common::device();
    let mut now = ready(&mut device, &view) + POLL_MS;
    get(&mut device, &view, now, "91 1");
    now += POLL_MS;
    let _ = pull(&mut device, now, &view);
    device.push(now, b"ok\r");
    let last_answer = now;
    // Polls go unanswered from here on.
    while now < last_answer + PEER_LOST_MS - REPLY_MS {
        now += 100;
        let _ = pull(&mut device, now, &view);
        assert!(device.extended());
    }
    now = last_answer + PEER_LOST_MS + 1;
    let _ = pull(&mut device, now, &view);
    assert!(!device.extended());
    assert!(device.take_extension_lost());
    assert!(!device.take_extension_lost());
}

#[test]
fn a_host_back_after_a_silence_gets_the_identity_lines_and_is_extended_again() {
    let view = view();
    let mut device = common::device();
    let mut now = ready(&mut device, &view) + POLL_MS;
    get(&mut device, &view, now, "91 1");
    let last_answer = now;
    while device.extended() {
        now += 100;
        let _ = pull(&mut device, now, &view);
    }
    assert!(now <= last_answer + PEER_LOST_MS + 100);
    // The host answers again: the identity lines come first, as after a restart.
    let mut line = pull(&mut device, now, &view);
    for _ in 0..100 {
        if line.starts_with("model") {
            break;
        }
        now += 100;
        line = pull(&mut device, now, &view);
    }
    assert_eq!(line, "model zhimi.airpurifier.mb3\r");
    device.push(now, b"ok\r");
    assert!(pull(&mut device, now, &view).starts_with("ble_config"));
    device.push(now, b"ok\r");
    assert!(pull(&mut device, now, &view).starts_with("mcu_version"));
    device.push(now, b"ok\r");
    now += POLL_MS;
    assert_eq!(get(&mut device, &view, now, "91 1"), "result 91 1 0 1\r");
    assert!(device.extended());
    // The replacement radio never acknowledged the old radio's snapshot.
    assert!(pull(&mut device, now, &view).starts_with("properties_changed 2 2 true "));
    device.push(now, b"ok\r");
    assert!(pull(&mut device, now, &view).starts_with("properties_changed 91 "));
}

#[test]
fn the_host_accepts_or_refuses_a_commissioning_request() {
    let view = view();
    let mut device = common::device();
    assert!(!device.request_commissioning(), "the host is not extended");
    let mut now = ready(&mut device, &view) + POLL_MS;
    get(&mut device, &view, now, "91 1");
    assert!(device.request_commissioning());
    assert!(!device.request_commissioning(), "one at a time");
    now += 1;
    assert_eq!(pull(&mut device, now, &view), "event_occured 91 1\r");
    device.push(now, b"ok\r");
    assert_eq!(
        device.take_commissioning(),
        Some(CommissioningAnswer::Accepted)
    );
    assert!(device.request_commissioning());
    now += 1;
    assert_eq!(pull(&mut device, now, &view), "event_occured 91 1\r");
    device.push(now, b"error\r");
    assert_eq!(
        device.take_commissioning(),
        Some(CommissioningAnswer::Refused)
    );
}

#[test]
fn a_commissioning_request_is_sent_three_times_at_most() {
    let view = view();
    let mut device = common::device();
    let mut now = ready(&mut device, &view) + POLL_MS;
    get(&mut device, &view, now, "91 1");
    assert!(device.request_commissioning());
    let mut sends = 0;
    for _ in 0..40 {
        now += 100;
        let line = pull(&mut device, now, &view);
        if line == "event_occured 91 1\r" {
            sends += 1;
        } else if line == "get_down\r" {
            device.push(now, b"down none\r");
        } else if !line.is_empty() {
            device.push(now, b"ok\r");
        }
    }
    assert_eq!(sends, usize::from(COMMISSION_TRIES));
    assert_eq!(
        device.take_commissioning(),
        Some(CommissioningAnswer::Unanswered)
    );
}

#[test]
fn with_nothing_to_report_the_device_sleeps_until_the_next_poll() {
    let view = view();
    let mut device = common::device();
    let mut now = ready(&mut device, &view) + POLL_MS;
    assert_eq!(get(&mut device, &view, now, "91 1"), "result 91 1 0 1\r");
    // The first report of service 91 after arming, acknowledged, then polls only.
    for _ in 0..20 {
        now += POLL_MS;
        loop {
            let line = pull(&mut device, now, &view);
            if line.is_empty() {
                break;
            }
            let answer: &[u8] = if line == "get_down\r" {
                b"down none\r"
            } else {
                b"ok\r"
            };
            device.push(now, answer);
        }
    }
    assert_eq!(pull(&mut device, now, &view), "");
    assert!(
        device.next_deadline_ms() > now,
        "deadline {} at {now}: the link task would spin",
        device.next_deadline_ms()
    );
}

#[test]
fn the_last_stop_shows_dashes_for_what_is_not_known() {
    for (note, text) in [(Some((7, 1)), "3,7,1"), (None, "3,-,-")] {
        let mut view = view();
        view.service91.last_stop.note = note;
        let mut device = common::device();
        let now = ready(&mut device, &view);
        assert_eq!(
            get(&mut device, &view, now + POLL_MS, "91 7"),
            format!("result 91 7 0 \"{text}\"\r")
        );
    }
}

#[test]
fn particle_diagnostics_bind_the_hex_reply_to_one_get() {
    let v = view();
    let mut dev = common::device();
    ready(&mut dev, &v);
    assert!(!dev.set_hex_reply(&[0]));
    for piid in [40, 41, 42, 44, 46] {
        let now = dev.next_deadline_ms();
        assert_eq!(pull(&mut dev, now, &v), "get_down\r");
        dev.push(now, format!("down get_properties 91 {piid}\r").as_bytes());
        assert_eq!(dev.diagnostic_get(), Some(piid));
        assert!(!dev.set_hex_reply(&[0; 61]));
        assert!(dev.set_hex_reply(&[0xde; 60]));
        assert!(!dev.set_hex_reply(&[0x01]));
        assert_eq!(
            pull(&mut dev, now, &v),
            format!("result 91 {piid} 0 \"{}\"\r", "de".repeat(60))
        );
        dev.push(now, b"ok\r");
    }
    let now = dev.next_deadline_ms();
    assert_eq!(get(&mut dev, &v, now, "91 44"), "result 91 44 -4004\r");
    let now = dev.next_deadline_ms();
    assert_eq!(
        get(&mut dev, &v, now, "91 44 91 15"),
        "result 91 44 -4004 91 15 0 39\r"
    );
}

#[test]
fn particle_diagnostics_reject_mixed_invalid_and_truncated_writes() {
    for (fields, valid) in [
        (format!("91 43 \"{}\"", "aF".repeat(48)), true),
        ("91 45 \"aF\"".into(), true),
        (format!("91 43 \"{}\"", "aF".repeat(49)), false),
        ("91 43 \"af\" 91 45 \"00\"".into(), false),
        ("91 43 \"af\" 91 21 3".into(), false),
        ("91 43 \"\"".into(), false),
        ("91 45 \"A\"".into(), false),
        ("91 43 \"g0\"".into(), false),
        ("91 43 90".into(), false),
        ("91 41 \"aF\"".into(), false),
    ] {
        let v = view();
        let mut dev = common::device();
        let now = ready(&mut dev, &v) + POLL_MS;
        assert_eq!(pull(&mut dev, now, &v), "get_down\r");
        dev.push(now, format!("down set_properties {fields}\r").as_bytes());
        let mut decoded = [0; 48];
        let length = dev.service91_hex_write(&mut decoded);
        assert_eq!(length.is_some(), valid, "{fields}");
        if let Some(len) = length {
            assert_eq!(len, if fields.starts_with("91 43") { 48 } else { 1 });
            assert!(decoded[..len].iter().all(|&b| b == 0xaf));
        }
    }
}

#[test]
fn pm10_is_reannounced_after_a_gap_or_sensor_swap_even_at_the_same_value() {
    let mut view = common::view();
    let mut device = common::device();
    let mut now = ready(&mut device, &view) + POLL_MS;
    get(&mut device, &view, now, "91 1");

    for (kind, pm10, expected) in [
        (0x42, Some(0), 1),
        (0x42, None, 0),
        (0x42, Some(0), 1),
        (0x44, Some(0), 1),
        (0x44, Some(0), 0),
    ] {
        view.service91.sensor_kind = Some(kind);
        view.service91.particles.pm10 = pm10;
        let mut announced = 0;
        for _ in 0..10 {
            now += POLL_MS;
            loop {
                let line = pull(&mut device, now, &view);
                if line.is_empty() {
                    break;
                }
                if line.starts_with("properties_changed") && line.contains(" 91 11 0") {
                    announced += 1;
                }
                let reply: &[u8] = if line == "get_down\r" {
                    b"down none\r"
                } else {
                    b"ok\r"
                };
                device.push(now, reply);
            }
        }
        assert_eq!(announced, expected, "header {kind:x}, PM10 {pm10:?}");
    }
}

#[test]
fn the_probe_must_fit_in_the_get_reply_to_enable_extensions() {
    let mut view = view();
    view.service91.capabilities |= miio_device::range::CAPABILITY;
    let mut device = common::device();
    let now = ready(&mut device, &view) + POLL_MS;
    let large = "91 30 ".repeat(16);
    let partial = get(&mut device, &view, now, &format!("{large}91 1"));
    assert!(partial.starts_with("result 91 30 0 "));
    assert!(!partial.contains(" 91 1 0 1"));
    assert!(!device.extended(), "the probe was omitted");
    let poll = device.next_deadline_ms();
    assert_eq!(pull(&mut device, poll, &view), "get_down\r");
    device.push(poll, b"down range_get 91 62 91 21 1\r");
    assert_eq!(pull(&mut device, poll, &view), "result 91 62 -4004\r");
    device.push(poll, b"ok\r");
    let next = device.next_deadline_ms();
    assert_eq!(get(&mut device, &view, next, "91 1"), "result 91 1 0 1\r");
    assert!(device.extended());
}
