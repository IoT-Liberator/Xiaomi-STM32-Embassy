//! The lines with which the controller announces itself: their order, their repeats and the
//! requests of the host for one of them.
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

use common::{device, pull, ready, view};
use miio_device::{IDENTITY_RETRY_MS, POLL_MS, REPLY_MS};

#[test]
fn the_start_announces_model_ble_and_version_in_the_original_order() {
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
    let mut device = common::device_with_version(*b"v1.0");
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
fn a_request_for_model_or_version_repeats_only_that_line() {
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
