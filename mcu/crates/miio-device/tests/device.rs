#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::unreadable_literal,
    clippy::assert_is_empty,
    unused_must_use
)]
//! Host tests for the device-side MIIO engine.

use miio_device::{Device, IDENTITY_RETRY_MS, LINE_MAX, NetState, POLL_MS, REPLY_MS, View};

fn device() -> Device {
    Device::new(0, *b"0100")
}

fn view() -> View {
    View {
        power: false,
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
        product: miio_device::profile::ProductData::default(),
        ext: miio_device::Ext::default(),
        service91: miio_device::Service91::default(),
    }
}

fn pull(device: &mut Device, now: u64, view: &View) -> Vec<u8> {
    let mut out = [0u8; 512];
    let n = device.poll_tx(now, view, &mut out);
    out[..n].to_vec()
}

fn identify(device: &mut Device, view: &View) {
    assert_eq!(pull(device, 0, view), b"model zhimi.airpurifier.mb3\r");
    device.push(1, b"ok\r");
    assert_eq!(pull(device, 1, view), b"ble_config set 1182 0100\r");
    device.push(1, b"ok\r");
    assert_eq!(pull(device, 1, view), b"mcu_version 0100\r");
    device.push(2, b"ok\r");
}

#[test]
fn settled_set_and_get_match_the_map() {
    let mut device = device();
    let view = view();
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down set_properties 2 2 true 5 1 false 2 5 3\r");
    device.settle_set(&[0, 0, 0]);
    assert_eq!(pull(&mut device, 3, &view), b"result 2 2 0 5 1 0 2 5 0\r");
    device.push(4, b"ok\r");
    assert_eq!(pull(&mut device, 2 + POLL_MS, &view), b"get_down\r");
    device.push(
        210,
        b"down get_properties 2 2 2 5 10 10 3 6 3 7 3 8 2 1 2 4\r",
    );
    assert_eq!(
        pull(&mut device, 210, &view),
        b"result 2 2 0 false 2 5 0 0 10 10 0 0 3 6 0 12 3 7 0 40 3 8 0 21.5 2 1 0 0 2 4 0 1\r"
    );
}

#[test]
fn unknown_sensor_and_action_do_not_invent_a_value() {
    let mut device = device();
    let mut view = view();
    view.pm25 = None;
    view.humidity = Some(101);
    view.temp_deci = Some(-400);
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    view.motor_rpm = None;
    device.push(3, b"down get_properties 3 6 3 7 3 8 10 8 14 9\r");
    assert_eq!(
        pull(&mut device, 3, &view),
        b"result 3 6 -4004 3 7 -4004 3 8 0 -40.0 10 8 -4004 14 9 -4001\r"
    );
    device.push(4, b"ok\r");
    assert_eq!(pull(&mut device, 2 + POLL_MS, &view), b"get_down\r");
    device.push(210, b"down action 2 1\r");
    assert_eq!(device.action(), Some((2, 1)));
    assert_eq!(pull(&mut device, 210, &view), b"result 2 1 -4003\r");
}

fn ready(device: &mut Device, view: &View) {
    identify(device, view);
    assert_eq!(pull(device, 2, view), b"get_down\r");
}

#[test]
fn a_full_stock_batch_of_32_is_answered() {
    let mut device = device();
    let view = view();
    ready(&mut device, &view);
    let mut line = b"down get_properties".to_vec();
    for _ in 0..32 {
        line.extend_from_slice(b" 2 2");
    }
    line.push(b'\r');
    device.push(3, &line);
    let mut want = b"result".to_vec();
    for _ in 0..32 {
        want.extend_from_slice(b" 2 2 0 false");
    }
    want.push(b'\r');
    assert_eq!(pull(&mut device, 3, &view), want);
}

#[test]
fn a_result_that_does_not_fit_leaves_the_last_entries_out() {
    let mut device = device();
    let view = view();
    ready(&mut device, &view);
    let mut line = b"down get_properties".to_vec();
    for _ in 0..32 {
        line.extend_from_slice(b" 65535 65535");
    }
    line.push(b'\r');
    device.push(3, &line);
    let mut out = [0u8; 120];
    let n = device.poll_tx(3, &view, &mut out);
    let text = &out[..n];
    assert!(text.starts_with(b"result 65535 65535 -4001"));
    assert!(text.ends_with(b"-4001\r"));
    // "result" plus six 18-byte entries; a seventh would leave no room for the CR.
    assert_eq!(n, 6 + 6 * 18 + 1);
}

#[test]
fn model_request_resends_only_the_model() {
    let mut device = device();
    let view = view();
    ready(&mut device, &view);
    device.push(3, b"down MIIO_model_req\r");
    assert_eq!(
        pull(&mut device, 3, &view),
        b"model zhimi.airpurifier.mb3\r"
    );
    device.push(4, b"ok\r");
    assert_eq!(pull(&mut device, 2 + POLL_MS, &view), b"get_down\r");
    device.push(210, b"down MIIO_mcu_version_req\r");
    assert_eq!(pull(&mut device, 210, &view), b"mcu_version 0100\r");
    device.push(211, b"ok\r");
    assert_eq!(pull(&mut device, 2 + 2 * POLL_MS, &view), b"get_down\r");
}

#[test]
fn unknown_down_gets_the_stock_error() {
    let mut device = device();
    let view = view();
    ready(&mut device, &view);
    device.push(3, b"down frobnicate 1 2\r");
    assert_eq!(
        pull(&mut device, 3, &view),
        b"error \"command error\" -5001\r"
    );
}

#[test]
fn events_are_sent_until_acknowledged() {
    let mut device = device();
    let view = view();
    identify(&mut device, &view);
    assert!(device.push_event(9, 2));
    assert_eq!(pull(&mut device, 2, &view), b"event_occured 9 2\r");
    device.push(3, b"error\r");
    assert_eq!(pull(&mut device, 3, &view), b"event_occured 9 2\r");
    device.push(4, b"ok\r");
    assert_eq!(device.events_pending(), 0);
    assert_eq!(pull(&mut device, 4, &view), b"get_down\r");
}

#[test]
fn an_event_is_dropped_after_three_unanswered_sends() {
    let mut device = device();
    let view = view();
    identify(&mut device, &view);
    assert!(device.push_event(9, 1));
    let mut now = 2;
    for _ in 0..3 {
        assert_eq!(pull(&mut device, now, &view), b"event_occured 9 1\r");
        now += REPLY_MS;
    }
    assert_eq!(pull(&mut device, now, &view), b"get_down\r");
    assert_eq!(device.events_pending(), 0);
}

#[test]
fn network_token_is_stored() {
    let mut device = device();
    let view = view();
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down MIIO_net_change local\r");
    assert_eq!(device.network(), Some(NetState::Local));
    device.push(3, b"down MIIO_net_change no-such\r");
    assert_eq!(device.network(), Some(NetState::Local));
}

#[test]
fn updating_takes_an_optional_percent() {
    let mut device = device();
    let view = view();
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down MIIO_net_change updating 42\r");
    assert_eq!(device.network(), Some(NetState::Updating));
    assert_eq!(device.update_progress().shown(), Some(42));
    assert_eq!(device.update_progress().last(), Some(42));
}

#[test]
fn garbage_overlong_and_truncated_lines_stay_bounded() {
    let mut device = device();
    let view = view();
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"\x00junk\rdown none\r");
    assert_eq!(pull(&mut device, 2 + POLL_MS, &view), b"get_down\r");
    device.push(203, b"down non");
    assert!(pull(&mut device, 203, &view).is_empty());
    device.push(204, b"e\r");
    assert_eq!(pull(&mut device, 204 + POLL_MS, &view), b"get_down\r");
    let mut huge = vec![b'A'; LINE_MAX + 5];
    huge.extend_from_slice(b"\rdown none\r");
    device.push(405, &huge);
}

#[test]
fn parser_consumes_arbitrary_bytes() {
    let mut device = device();
    let view = view();
    let mut now = 0u64;
    let mut state = 0u32;
    for _ in 0..200 {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let len = (state % 80) as usize;
        let mut bytes = vec![0u8; len];
        for (i, byte) in bytes.iter_mut().enumerate() {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *byte = (state >> (i % 8)) as u8;
        }
        device.push(now, &bytes);
        let _ = pull(&mut device, now, &view);
        now = now.saturating_add(50);
    }
}

#[test]
fn boot_announces_model_ble_config_and_version_in_stock_order() {
    let view = view();
    let mut device = device();
    assert_eq!(
        pull(&mut device, 0, &view),
        b"model zhimi.airpurifier.mb3\r"
    );
    device.push(1, b"ok\r");
    assert_eq!(pull(&mut device, 1, &view), b"ble_config set 1182 0100\r");
    device.push(2, b"ok\r");
    assert_eq!(pull(&mut device, 2, &view), b"mcu_version 0100\r");
}

#[test]
fn each_identity_line_repeats_until_its_own_ok() {
    let view = view();
    let mut device = device();
    let model = b"model zhimi.airpurifier.mb3\r".to_vec();
    // No answer: after the reply bound the same line goes out again.
    assert_eq!(pull(&mut device, 0, &view), model);
    assert_eq!(pull(&mut device, REPLY_MS - 1, &view), b"");
    assert_eq!(pull(&mut device, REPLY_MS, &view), model);
    // `error` is not an acknowledgement: the line is repeated after the retry pause.
    device.push(REPLY_MS + 1, b"error\r");
    assert_eq!(pull(&mut device, REPLY_MS + 1, &view), b"");
    let retry = REPLY_MS + 1 + IDENTITY_RETRY_MS;
    assert_eq!(pull(&mut device, retry - 1, &view), b"");
    assert_eq!(pull(&mut device, retry, &view), model);
    device.push(retry + 1, b"ok\r");
    let ble = b"ble_config set 1182 0100\r".to_vec();
    assert_eq!(pull(&mut device, retry + 1, &view), ble);
    // The host went quiet after `model`: still no `mcu_version` and no poll before `ok`.
    assert_eq!(pull(&mut device, retry + 1 + REPLY_MS, &view), ble);
    device.push(retry + 2 + REPLY_MS, b"ok\r");
    assert_eq!(
        pull(&mut device, retry + 2 + REPLY_MS, &view),
        b"mcu_version 0100\r"
    );
    assert_eq!(
        pull(&mut device, retry + 2 + 2 * REPLY_MS, &view),
        b"mcu_version 0100\r"
    );
    device.push(retry + 3 + 2 * REPLY_MS, b"ok\r");
    assert_eq!(
        pull(&mut device, retry + 3 + 2 * REPLY_MS, &view),
        b"get_down\r"
    );
}

#[test]
fn ble_config_without_version_digits_leaves_the_version_out() {
    let view = view();
    let mut device = Device::new(0, *b"v1.0");
    assert_eq!(
        pull(&mut device, 0, &view),
        b"model zhimi.airpurifier.mb3\r"
    );
    device.push(1, b"ok\r");
    assert_eq!(pull(&mut device, 1, &view), b"ble_config set 1182\r");
    device.push(2, b"ok\r");
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
}

#[test]
fn update_fw_is_taken_once_and_silences_the_device() {
    let view = view();
    let mut device = device();
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    assert!(!device.take_update_request());
    device.push(3, b"down update_fw\r");
    assert!(device.update_quiet());
    assert!(device.take_update_request());
    assert!(!device.take_update_request());
    // Quiet: no poll, no report, whatever arrives, until the reset that follows.
    device.push(4, b"down get_properties 2 2\r");
    for t in [5, 1_000, 10_000, 60_000] {
        assert!(pull(&mut device, t, &view).is_empty());
    }
    assert_eq!(device.next_deadline_ms(), u64::MAX);
    assert!(device.update_quiet());
    assert!(!device.take_update_request());
}

#[test]
fn update_fw_with_extra_words_or_outside_a_poll_is_ignored() {
    let view = view();
    let mut device = device();
    identify(&mut device, &view);
    // Unsolicited: no poll is outstanding.
    device.push(3, b"down update_fw\r");
    assert!(!device.take_update_request());
    assert_eq!(pull(&mut device, 3, &view), b"get_down\r");
    device.push(4, b"down update_fw now\r");
    assert!(!device.take_update_request());
    assert!(!device.update_quiet());
}

#[test]
fn restore_is_sent_after_identification_until_acknowledged() {
    let view = view();
    let mut device = device();
    device.request_restore();
    // Identification first.
    assert_eq!(
        pull(&mut device, 0, &view),
        b"model zhimi.airpurifier.mb3\r"
    );
    device.push(1, b"ok\r");
    assert_eq!(pull(&mut device, 1, &view), b"ble_config set 1182 0100\r");
    device.push(1, b"ok\r");
    assert_eq!(pull(&mut device, 1, &view), b"mcu_version 0100\r");
    device.push(2, b"ok\r");
    assert_eq!(pull(&mut device, 2, &view), b"restore\r");
    // No answer: sent again, at most RESTORE_TRIES times in all.
    let later = 2 + 10_000;
    assert_eq!(pull(&mut device, later, &view), b"restore\r");
    device.push(later, b"ok\r");
    assert!(!device.restore_pending());
    assert_ne!(pull(&mut device, later + 1, &view), b"restore\r");
}

#[test]
fn restore_gives_up_after_its_tries() {
    let view = view();
    let mut device = device();
    identify(&mut device, &view);
    device.request_restore();
    let mut now = 2;
    let mut sent = 0;
    for _ in 0..10 {
        now += 10_000;
        let line = pull(&mut device, now, &view);
        if line == b"restore\r" {
            sent += 1;
        } else if !line.is_empty() {
            device.push(now, b"ok\r");
        }
    }
    assert_eq!(sent, usize::from(miio_device::RESTORE_TRIES));
    assert!(!device.restore_pending());
}

#[test]
fn pm_above_600_goes_out_as_600_with_success() {
    let mut device = device();
    let mut view = view();
    view.pm25 = Some(601);
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down get_properties 3 6\r");
    assert_eq!(pull(&mut device, 3, &view), b"result 3 6 0 600\r");
}

#[test]
fn the_report_carries_pm_above_600_as_600() {
    let mut device = device();
    let mut view = view();
    view.pm25 = Some(1_000);
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down none\r");
    let report = String::from_utf8(pull(&mut device, 3, &view)).unwrap();
    assert!(report.contains(" 3 6 600 "), "{report}");
}

#[test]
fn stock_extension_formats() {
    let mut device = device();
    let mut view = view();
    view.ext = miio_device::Ext {
        filter_max_h: Some(3500),
        filter_use_h: Some(12),
        speeds: Some([2150, 1900, 1600, 1300, 770, 390, 2150]),
        favorite_index: Some(15),
        use_time_s: Some(4_944_837),
        purify_volume: Some(77),
        aqi_sum: Some(100),
        aqi_samples: Some(8),
        aqi_bands: Some([35, 75, 115, 150, 250]),
        aqi_level: Some(1),
        aqi_heartbeat: 60,
        tag_uid: Some([0x04, 0xa1, 0x02, 0x0b, 0x3c, 0x5d, 0x80]),
        tag_pages: Some([1, 2, 3, 4, 0xa, 0xb, 0xc, 0xd, 0, 0, 0, 0, 0xff, 0x10, 0, 1]),
        app_extra: Some(-2),
        country: Some(44),
        channel: 0,
        cola: Some(*b"abc\0\0\0\0\0\0\0\0\0\0\0\0\0de\xff\0\0\0\0\0\0\0\0\0\0\0\0\0"),
        reboot_cause: 0,
        hw_version: Some(0),
        i2c_errors: Some(30797),
        temp_unit: Some(0),
    };
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(
        3,
        b"down get_properties 9 1 9 2 10 1 10 6 10 7 10 10 12 1 13 2 13 4 13 5 13 6\r",
    );
    assert_eq!(
        pull(&mut device, 3, &view),
        b"result 9 1 0 3500 9 2 0 12 10 1 0 2150 10 6 0 390 10 7 0 2150 10 10 0 0 12 1 0 4944837 13 2 0 12 13 4 0 \"35,75,115,150,250\" 13 5 0 \"ready\" 13 6 0 75\r"
    );
    device.push(4, b"ok\r");
    let report = pull(&mut device, 4, &view);
    assert!(report.ends_with(
        b" 12 1 4944837 13 1 77 13 6 75 14 1 \"80:5d:3c:b:2:a1:4\" 15 9 30797 15 10 1 15 12 0\r"
    ));
    assert!(report.starts_with(b"properties_changed 2 2 false 2 5 0 2 4 1 10 10 0 "));
    device.push(4, b"ok\r");
    assert_eq!(pull(&mut device, 400, &view), b"get_down\r");
    device.push(
        401,
        b"down get_properties 13 7 13 8 13 9 14 1 14 3 14 5 15 1 15 2 15 4 15 9 15 11 15 12\r",
    );
    assert_eq!(
        pull(&mut device, 401, &view),
        b"result 13 7 0 0 13 8 0 1 13 9 0 60 14 1 0 \"80:5d:3c:b:2:a1:4\" 14 3 0 \"a:b:c:d\" 14 5 0 \"ff:10:0:1\" 15 1 0 -2 15 2 0 44 15 4 0 \"abcde\" 15 9 0 30797 15 11 0 44 15 12 0 0\r"
    );
    device.push(402, b"ok\r");
    view.ext.aqi_level = None;
    view.ext.tag_pages = None;
    assert_eq!(pull(&mut device, 800, &view), b"get_down\r");
    device.push(801, b"down get_properties 13 5 13 7 14 2\r");
    assert_eq!(
        pull(&mut device, 801, &view),
        b"result 13 5 0 \"waiting\" 13 7 0 1 14 2 0 \"0:0:0:0\"\r"
    );
}

#[test]
fn net_and_time_are_asked_between_polls() {
    let mut device = device();
    let view = view();
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down none\r");
    let _ = pull(&mut device, 3, &view);
    device.push(4, b"ok\r");
    let mut now = 4;
    // Polls only, until the first query is due.
    while now < miio_device::QUERY_FIRST_MS {
        now += 200;
        assert_eq!(pull(&mut device, now, &view), b"get_down\r");
        device.push(now, b"down none\r");
    }
    assert_eq!(pull(&mut device, now + 1, &view), b"net\r");
    device.push(now + 2, b"cloud\r");
    assert_eq!(device.network(), Some(NetState::Cloud));
    assert_eq!(pull(&mut device, now + 3, &view), b"time posix\r");
    device.push(now + 4, b"1700000000\r");
    assert_eq!(pull(&mut device, now + 200, &view), b"get_down\r");
    device.push(now + 201, b"down MIIO_net_change stop\r");
    assert_eq!(device.network(), Some(NetState::Stop));
    // With a time from the ESP32 the next question comes after an hour, not after a minute.
    let due = now + 4 + miio_device::TIME_QUERY_MS;
    now += 201;
    while now + POLL_MS < due {
        now += POLL_MS;
        assert_eq!(pull(&mut device, now, &view), b"get_down\r");
        device.push(now, b"down none\r");
        assert!(pull(&mut device, now, &view).is_empty());
    }
    now += POLL_MS;
    assert_eq!(pull(&mut device, now, &view), b"get_down\r");
    device.push(now, b"down none\r");
    assert_eq!(pull(&mut device, now, &view), b"time posix\r");
}

#[test]
fn a_quoted_set_value_is_kept_for_the_caller() {
    let mut device = device();
    let view = view();
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down set_properties 15 4 \"hello\" 2 2 true\r");
    assert_eq!(
        device.set_prop(0).map(|p| p.value),
        Some(miio_device::Scalar::Text)
    );
    assert_eq!(device.set_text(), b"hello");
}

#[test]
fn a_wide_view_carries_pm_up_to_1000() {
    let mut device = device();
    let mut view = view();
    view.pm25 = Some(1_200);
    view.pm25_wide = true;
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down get_properties 3 6\r");
    assert_eq!(pull(&mut device, 3, &view), b"result 3 6 0 1000\r");
}

#[test]
fn a_counter_beyond_the_int_range_is_left_out() {
    let mut device = device();
    let mut view = view();
    view.ext.use_time_s = Some(u32::MAX);
    view.ext.purify_volume = Some(1_000);
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down none\r");
    let report = String::from_utf8(pull(&mut device, 3, &view)).unwrap();
    assert!(!report.contains(" 12 1 "), "{report}");
    assert!(report.contains(" 13 1 1000"), "{report}");
    device.push(3, b"ok\r");
    assert_eq!(pull(&mut device, 400, &view), b"get_down\r");
    device.push(400, b"down get_properties 12 1\r");
    assert_eq!(pull(&mut device, 400, &view), b"result 12 1 -4004\r");
}

#[test]
fn a_refused_report_waits_before_the_next_one() {
    let mut device = device();
    let view = view();
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down none\r");
    assert!(pull(&mut device, 3, &view).starts_with(b"properties_changed"));
    device.push(3, b"error\r");
    let mut now = 3;
    let mut reports = 0;
    while now < 3 + miio_device::REPORT_RETRY_MS - 10 {
        now += 10;
        let line = pull(&mut device, now, &view);
        if line.starts_with(b"properties_changed") {
            reports += 1;
        }
        if line == b"get_down\r" {
            device.push(now, b"down none\r");
        }
    }
    assert_eq!(reports, 0, "report sent again before the retry time");
    assert!(device.next_deadline_ms() <= 3 + miio_device::REPORT_RETRY_MS);
    now = 3 + miio_device::REPORT_RETRY_MS;
    let mut line = pull(&mut device, now, &view);
    if line == b"get_down\r" {
        device.push(now, b"down none\r");
        line = pull(&mut device, now, &view);
    }
    assert!(
        line.starts_with(b"properties_changed"),
        "{}",
        String::from_utf8_lossy(&line)
    );
}

#[test]
fn erased_eeprom_words_stay_out_of_the_report() {
    let mut device = device();
    let mut view = view();
    view.favorite = 7;
    view.ext.favorite_index = Some(15);
    view.ext.aqi_bands = Some([35, 65_535, 115, 150, 250]);
    view.ext.temp_unit = Some(-1);
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down none\r");
    let report = String::from_utf8(pull(&mut device, 3, &view)).unwrap();
    assert!(report.contains(" 10 10 7 "), "{report}");
    assert!(!report.contains(" 13 6 "), "{report}");
    assert!(!report.contains(" 15 12 "), "{report}");
}

#[test]
fn a_motor_speed_beyond_the_host_range_is_no_value() {
    let mut device = device();
    let mut view = view();
    view.motor_rpm = Some(36_135);
    view.motor_set_rpm = Some(3_001);
    ready(&mut device, &view);
    device.push(3, b"down get_properties 10 8 10 9\r");
    assert_eq!(
        pull(&mut device, 3, &view),
        b"result 10 8 -4004 10 9 -4004\r"
    );
    view.motor_rpm = Some(3_000);
    view.motor_set_rpm = Some(1_200);
    device.push(4, b"ok\r");
    assert_eq!(pull(&mut device, 2 + POLL_MS, &view), b"get_down\r");
    device.push(210, b"down get_properties 10 8 10 9\r");
    assert_eq!(
        pull(&mut device, 210, &view),
        b"result 10 8 0 3000 10 9 0 1200\r"
    );
}
