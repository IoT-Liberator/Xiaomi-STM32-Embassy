#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::unreadable_literal
)]
//! Service 91 on the device side (`docs/MIIO_EXTENSIONS.md` §2, §3, §6): the probe and arming,
//! the value formats, the reports of their own, and the commissioning request.

use miio_device::{
    COMMISSION_TRIES, Commission, Device, Ext16, LastStop, PEER_LOST_MS, POLL_MS, REPLY_MS, View,
    caps,
};

fn view() -> View {
    View {
        power: true,
        mode: 0,
        preset: 1,
        favorite: 0,
        pm25: Some(12),
        pm25_wide: false,
        humidity: Some(40),
        temp_deci: Some(215),
        fault: 0,
        filter_life: Some(80),
        filter_hours: Some(100),
        child_lock: false,
        brightness: 1,
        buzzer: true,
        motor_rpm: Some(390),
        motor_set_rpm: Some(388),
        door_open: false,
        #[cfg(feature = "product-io")]
        product: miio_device::profile::ProductData::default(),
        ext: miio_device::Ext::default(),
        ext16: Ext16 {
            last_stop: LastStop {
                cause: 3,
                note: Some((7, 1)),
            },
            caps: caps::PAIRING_CODE | caps::CURVES,
            faults: 0,
            image: Some((171_728, 0x0a1b_2c3d)),
            version: (0, 1, 0, 0x2a),
            uid: Some([
                0x00, 0x1f, 0x00, 0x3a, 0x34, 0x32, 0x51, 0x0d, 0x32, 0x33, 0x38, 0x31,
            ]),
            pm1: Some(7),
            pm10: None,
            sensor_fan: None,
            sensor_serial: Some([0x0102, 0x0304, 0xa0b0, 0x0000, 0xffff]),
            sensor_kind: Some(0x44),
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
    }
}

fn pull(device: &mut Device, now: u64, view: &View) -> String {
    let mut out = [0u8; 512];
    let n = device.poll_tx(now, view, &mut out);
    String::from_utf8(out[..n].to_vec()).unwrap()
}

/// Identity lines and the stock report, acknowledged; returns the time.
fn ready(device: &mut Device, view: &View) -> u64 {
    assert_eq!(pull(device, 0, view), "model zhimi.airpurifier.mb3\r");
    device.push(1, b"ok\r");
    assert!(pull(device, 1, view).starts_with("ble_config"));
    device.push(1, b"ok\r");
    assert!(pull(device, 1, view).starts_with("mcu_version"));
    device.push(2, b"ok\r");
    assert_eq!(pull(device, 2, view), "get_down\r");
    device.push(3, b"down none\r");
    assert!(pull(device, 3, view).starts_with("properties_changed 2 2 true"));
    device.push(4, b"ok\r");
    4
}

/// Ask with `get_properties` at the next poll and return the result line.
fn get(device: &mut Device, view: &View, now: u64, ids: &str) -> String {
    assert_eq!(pull(device, now, view), "get_down\r");
    device.push(now, format!("down get_properties {ids}\r").as_bytes());
    let line = pull(device, now, view);
    device.push(now, b"ok\r");
    line
}

#[test]
fn stock_peer_sees_nothing_of_service_16() {
    let view = view();
    let mut device = Device::new(0, *b"0100");
    let mut now = ready(&mut device, &view);
    for _ in 0..50 {
        now += POLL_MS;
        let line = pull(&mut device, now, &view);
        assert!(!line.contains(" 91 "), "unarmed: {line}");
        device.push(now, b"down none\r");
    }
    assert!(!device.armed());
}

#[test]
fn the_probe_arms_and_answers_version_1() {
    let view = view();
    let mut device = Device::new(0, *b"0100");
    let now = ready(&mut device, &view) + POLL_MS;
    assert_eq!(get(&mut device, &view, now, "91 1"), "result 91 1 0 1\r");
    assert!(device.armed());
}

#[test]
fn values_have_the_specified_spelling() {
    let view = view();
    let mut device = Device::new(0, *b"0100");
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
    let line = get(&mut device, &view, now + POLL_MS, "91 30 91 20 91 8 91 31");
    assert_eq!(
        line,
        "result 91 30 0 \"1,0,8,1,1,3,100,0,5,1,100,0,5,123,640,640\" 91 20 -4004 91 8 -4001 \
         91 31 -4004\r"
    );
}

#[test]
fn reports_of_service_16_go_on_their_own_line_once_armed() {
    let mut view = view();
    let mut device = Device::new(0, *b"0100");
    let mut now = ready(&mut device, &view) + POLL_MS;
    get(&mut device, &view, now, "91 1");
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
    view.ext16.curve.as_mut().unwrap()[14] = Some(700);
    view.ext16.pm1 = Some(9);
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
fn a_silent_host_disarms_after_three_seconds() {
    let view = view();
    let mut device = Device::new(0, *b"0100");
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
        assert!(device.armed());
    }
    now = last_answer + PEER_LOST_MS + 1;
    let _ = pull(&mut device, now, &view);
    assert!(!device.armed());
    assert!(device.take_disarmed());
    assert!(!device.take_disarmed());
}

#[test]
fn a_host_back_after_a_silence_is_announced_to_and_rearms() {
    let view = view();
    let mut device = Device::new(0, *b"0100");
    let mut now = ready(&mut device, &view) + POLL_MS;
    get(&mut device, &view, now, "91 1");
    let last_answer = now;
    while device.armed() {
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
    assert!(device.armed());
}

#[test]
fn commissioning_request_is_answered_ok_or_error() {
    let view = view();
    let mut device = Device::new(0, *b"0100");
    assert!(!device.request_commissioning(), "not armed");
    let mut now = ready(&mut device, &view) + POLL_MS;
    get(&mut device, &view, now, "91 1");
    assert!(device.request_commissioning());
    assert!(!device.request_commissioning(), "one at a time");
    now += 1;
    assert_eq!(pull(&mut device, now, &view), "event_occured 91 1\r");
    device.push(now, b"ok\r");
    assert_eq!(device.take_commissioning(), Some(Commission::Accepted));
    assert!(device.request_commissioning());
    now += 1;
    assert_eq!(pull(&mut device, now, &view), "event_occured 91 1\r");
    device.push(now, b"error\r");
    assert_eq!(device.take_commissioning(), Some(Commission::Refused));
}

#[test]
fn commissioning_request_is_sent_three_times_at_most() {
    let view = view();
    let mut device = Device::new(0, *b"0100");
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
    assert_eq!(device.take_commissioning(), Some(Commission::Unanswered));
}

#[test]
fn an_armed_quiet_device_sleeps_until_the_next_poll() {
    let view = view();
    let mut device = Device::new(0, *b"0100");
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
fn the_last_stop_names_what_is_kept() {
    for (note, text) in [(Some((7, 1)), "3,7,1"), (None, "3,-,-")] {
        let mut view = view();
        view.ext16.last_stop.note = note;
        let mut device = Device::new(0, *b"0100");
        let now = ready(&mut device, &view);
        assert_eq!(
            get(&mut device, &view, now + POLL_MS, "91 7"),
            format!("result 91 7 0 \"{text}\"\r")
        );
    }
}
