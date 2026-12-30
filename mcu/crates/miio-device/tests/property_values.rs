//! MIIO v17 GET, SET and report formats, domains and result codes.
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

mod common;

use common::{device, identify, probe, pull, ready, view};

#[test]
fn v17_air_bands_preserve_order_for_every_writable_threshold() {
    use miio_device::profile::ranges::{aqi_good_range, v17_aqi_bands};
    assert_eq!(aqi_good_range(), 36..=114);
    for raw in [None, Some(0), Some(35), Some(115), Some(u32::MAX)] {
        assert_eq!(v17_aqi_bands(raw), [35, 75, 115, 150, 250]);
    }
    for good in 36..=114 {
        let limits = v17_aqi_bands(Some(good));
        assert_eq!(u32::from(limits[1]), good);
        assert!(limits.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
// A 3H reserves a 100 ms result slot in addition to its 180 ms poll.
const AFTER_COMMAND_MS: u64 = 280;

#[test]
fn a_set_returns_its_codes_and_a_get_the_values() {
    let mut device = device();
    let view = view();
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down set_properties 2 2 true 5 1 false 2 5 3\r");
    device.answer_set(&[0, 0, 0]);
    assert_eq!(pull(&mut device, 3, &view), b"result 2 2 0 5 1 0 2 5 0\r");
    device.push(4, b"ok\r");
    assert_eq!(
        pull(&mut device, 2 + AFTER_COMMAND_MS, &view),
        b"get_down\r"
    );
    device.push(
        290,
        b"down get_properties 2 2 2 5 10 10 3 6 3 7 3 8 2 1 2 4\r",
    );
    assert_eq!(
        pull(&mut device, 290, &view),
        b"result 2 2 0 false 2 5 0 0 10 10 0 0 3 6 0 12 3 7 0 40 3 8 0 21.5 2 1 0 0 2 4 0 1\r"
    );
}

#[test]
fn missing_readings_and_unhandled_ids_get_an_error_code() {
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
    assert_eq!(
        pull(&mut device, 2 + AFTER_COMMAND_MS, &view),
        b"get_down\r"
    );
    device.push(290, b"down action 2 1\r");
    assert_eq!(device.action(), Some((2, 1)));
    assert_eq!(pull(&mut device, 290, &view), b"result 2 1 -4003\r");
}

#[test]
fn a_full_batch_of_32_is_answered() {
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
fn a_quoted_set_value_is_kept_for_the_caller() {
    let mut device = device();
    let view = view();
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down set_properties 15 4 \"hello\" 2 2 true\r");
    assert_eq!(
        device.pending_write(0).map(|p| p.value),
        Some(miio_device::WrittenValue::Text)
    );
    assert_eq!(device.pending_text(), b"hello");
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
    ready(&mut device, &view);
    probe(&mut device, &view, 3);
    let report = String::from_utf8(pull(&mut device, 3, &view)).unwrap();
    assert!(report.contains(" 3 6 600 "), "{report}");
}

#[test]
fn pm25_is_sent_up_to_1000_to_an_extended_host() {
    let mut device = device();
    let mut view = view();
    view.pm25 = Some(1_200);
    view.pm25_wide = true;
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    device.push(3, b"down get_properties 91 1 3 6\r");
    assert_eq!(pull(&mut device, 3, &view), b"result 91 1 0 1 3 6 0 1000\r");
}

#[test]
fn v17_stored_properties_keep_their_original_formats() {
    let mut device = device();
    let mut view = view();
    view.v17 = miio_device::V17Values {
        settings_loaded: true,
        filter_max_h: Some(3500),
        filter_write_max_h: Some(3500),
        tag_writable: true,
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
        b"down get_properties 91 1 9 1 9 2 10 1 10 6 10 7 10 10 12 1 13 2 13 4 13 5 13 6\r",
    );
    assert_eq!(
        pull(&mut device, 3, &view),
        b"result 91 1 0 1 9 1 0 3500 9 2 0 12 10 1 0 2150 10 6 0 390 10 7 0 2150 10 10 0 0 12 1 0 4944837 13 2 0 12 13 4 0 \"35,75,115,150,250\" 13 5 0 \"ready\" 13 6 0 75\r"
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
    view.v17.aqi_level = None;
    view.v17.tag_pages = None;
    assert_eq!(pull(&mut device, 800, &view), b"get_down\r");
    device.push(801, b"down get_properties 13 5 13 7 14 2\r");
    assert_eq!(
        pull(&mut device, 801, &view),
        b"result 13 5 0 \"waiting\" 13 7 0 1 14 2 0 \"0:0:0:0\"\r"
    );
}

#[test]
fn a_counter_beyond_the_int_range_is_left_out() {
    let mut device = device();
    let mut view = view();
    view.v17.use_time_s = Some(u32::MAX);
    view.v17.purify_volume = Some(1_000);
    ready(&mut device, &view);
    probe(&mut device, &view, 3);
    let report = String::from_utf8(pull(&mut device, 3, &view)).unwrap();
    assert!(!report.contains(" 12 1 "), "{report}");
    assert!(report.contains(" 13 1 1000"), "{report}");
    device.push(3, b"ok\r");
    assert_eq!(pull(&mut device, 400, &view), b"get_down\r");
    device.push(400, b"down get_properties 12 1\r");
    assert_eq!(pull(&mut device, 400, &view), b"result 12 1 -4004\r");
}

#[test]
fn erased_eeprom_words_stay_out_of_the_report() {
    let mut device = device();
    let mut view = view();
    view.favorite = 7;
    view.v17.favorite_index = Some(15);
    view.v17.aqi_bands = Some([35, 65_535, 115, 150, 250]);
    view.v17.temp_unit = Some(-1);
    ready(&mut device, &view);
    probe(&mut device, &view, 3);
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
    assert_eq!(
        pull(&mut device, 2 + AFTER_COMMAND_MS, &view),
        b"get_down\r"
    );
    device.push(290, b"down get_properties 10 8 10 9\r");
    assert_eq!(
        pull(&mut device, 290, &view),
        b"result 10 8 0 3000 10 9 0 1200\r"
    );
}
