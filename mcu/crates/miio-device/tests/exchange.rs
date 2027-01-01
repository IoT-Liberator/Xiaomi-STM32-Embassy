//! The exchange with the host after the start: events, network state, updates, `restore`, the
//! queries of our own, refused reports, and input that is no line.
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
use miio_device::{LINE_MAX, NetState, POLL_MS, REPLY_MS};

#[test]
fn a_pending_reply_does_not_require_a_second_transmission_in_the_same_pass() {
    let mut device = device();
    let mut view = view();
    ready(&mut device, &view);
    device.push(3, b"down get_properties 91 1\r");
    assert_eq!(pull(&mut device, 3, &view), b"result 91 1 0 1\r");
    view.power = true;
    for elapsed in [0, 60, 70, REPLY_MS - 1] {
        assert!(pull(&mut device, 3 + elapsed, &view).is_empty());
    }
}

#[test]
fn an_unknown_command_gets_the_original_error() {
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
fn an_unknown_network_state_leaves_the_last_one() {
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
fn updating_with_a_percentage_sets_network_state_and_progress() {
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
fn a_damaged_or_split_line_does_not_stop_the_polling() {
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
fn any_bytes_are_taken_without_a_panic() {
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
fn an_update_request_is_taken_once_and_silences_the_device() {
    let view = view();
    let mut device = device();
    identify(&mut device, &view);
    assert_eq!(pull(&mut device, 2, &view), b"get_down\r");
    assert!(!device.take_update_request());
    device.push(3, b"down update_fw\r");
    assert!(device.silenced_by_update());
    assert!(device.take_update_request());
    assert!(!device.take_update_request());
    // Quiet: no poll, no report, whatever arrives, until the reset that follows.
    device.push(4, b"down get_properties 2 2\r");
    for t in [5, 1_000, 10_000, 60_000] {
        assert!(pull(&mut device, t, &view).is_empty());
    }
    assert_eq!(device.next_deadline_ms(), u64::MAX);
    assert!(device.silenced_by_update());
    assert!(!device.take_update_request());
}

#[test]
fn an_update_request_with_another_word_or_outside_a_poll_is_ignored() {
    let view = view();
    let mut device = device();
    identify(&mut device, &view);
    // Unsolicited: no poll is outstanding.
    device.push(3, b"down update_fw\r");
    assert!(!device.take_update_request());
    assert_eq!(pull(&mut device, 3, &view), b"get_down\r");
    device.push(4, b"down update_fw now\r");
    assert!(!device.take_update_request());
    assert!(!device.silenced_by_update());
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
fn net_and_time_are_asked_between_polls() {
    let mut device = device();
    let view = view();
    ready(&mut device, &view);
    device.push(3, b"down none\r");
    let mut now = 4;
    // Polls only, until the first query is due.
    while now < miio_device::QUERY_FIRST_MS {
        now += 200;
        assert_eq!(pull(&mut device, now, &view), b"get_down\r");
        device.push(now, b"down none\r");
    }
    assert_eq!(pull_after_reports(&mut device, now + 1, &view), b"net\r");
    device.push(now + 2, b"cloud\r");
    assert_eq!(device.network(), Some(NetState::Cloud));
    assert_eq!(
        pull_after_reports(&mut device, now + 3, &view),
        b"time posix\r"
    );
    device.push(now + 4, b"1700000000\r");
    assert_eq!(pull(&mut device, now + 200, &view), b"get_down\r");
    device.push(now + 201, b"down MIIO_net_change stop\r");
    assert_eq!(device.network(), Some(NetState::Stop));
    // The clock stays quiet offline even after the refresh deadline.
    let due = now + 4 + miio_device::TIME_QUERY_MS;
    now += 201;
    while now + POLL_MS < due {
        now += POLL_MS;
        assert_eq!(pull(&mut device, now, &view), b"get_down\r");
        device.push(now, b"down none\r");
        assert!(pull_after_reports(&mut device, now, &view).is_empty());
    }
    now += POLL_MS;
    assert_eq!(pull(&mut device, now, &view), b"get_down\r");
    device.push(now, b"down none\r");
    assert!(pull_after_reports(&mut device, now, &view).is_empty());
    now += POLL_MS;
    assert_eq!(pull(&mut device, now, &view), b"get_down\r");
    device.push(now, b"down MIIO_net_change cloud\r");
    assert_eq!(pull_after_reports(&mut device, now, &view), b"time posix\r");
}

fn pull_after_reports(
    device: &mut miio_device::Device,
    now: u64,
    view: &miio_device::DeviceState,
) -> Vec<u8> {
    loop {
        let line = pull(device, now, view);
        if !line.starts_with(b"properties_changed ") {
            return line;
        }
        device.push(now, b"ok\r");
    }
}

#[test]
fn a_refused_extended_report_waits_before_the_next_one() {
    let mut device = device();
    let view = view();
    ready(&mut device, &view);
    probe(&mut device, &view, 3);
    let first = pull(&mut device, 3, &view);
    assert!(first.starts_with(b"properties_changed 2 2"));
    device.push(3, b"error\r");
    let mut now = 3;
    let mut reports = 0;
    while now < 3 + miio_device::REPORT_RETRY_MS - 10 {
        now += 10;
        let line = pull(&mut device, now, &view);
        if line.starts_with(b"properties_changed 91 ") {
            device.push(now, b"ok\r");
        } else if line.starts_with(b"properties_changed") {
            reports += 1;
        }
        if line == b"get_down\r" {
            device.push(now, b"down none\r");
        } else if line == b"net\r" {
            device.push(now, b"offline\r");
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
    assert_eq!(line, first);
}

#[test]
fn factory_poll_keeps_its_phase_within_a_radio_slot_and_restarts_after_a_missed_slot() {
    for (late, shift) in [(5, 0), (6, 0), (14, 0), (19, 0), (20, 20), (200, 200)] {
        let mut device = device();
        let view = view();
        ready(&mut device, &view);
        device.push(3, b"down none\r");
        let period = device.profile().factory_poll_ms;
        assert_eq!(pull(&mut device, period + late, &view), b"get_down\r");
        device.push(period + late, b"down none\r");
        let due = 2 * period + shift;
        assert_ne!(pull(&mut device, due - 1, &view), b"get_down\r");
        assert_eq!(pull(&mut device, due, &view), b"get_down\r");
    }
}

#[test]
fn factory_poll_after_an_interleaved_exchange_gets_a_full_quiet_interval() {
    let mut device = device();
    let view = view();
    ready(&mut device, &view);
    device.push(3, b"down none\r");
    let period = device.profile().factory_poll_ms;
    assert!(device.push_event(9, 2));
    assert_eq!(pull(&mut device, period - 1, &view), b"event_occured 9 2\r");
    let acknowledged = period + 19;
    device.push(acknowledged, b"ok\r");
    assert_eq!(pull(&mut device, acknowledged, &view), b"get_down\r");
    device.push(acknowledged + 1, b"down none\r");
    assert_ne!(pull(&mut device, 2 * period, &view), b"get_down\r");
    assert_eq!(
        pull(&mut device, acknowledged + period, &view),
        b"get_down\r"
    );
}
