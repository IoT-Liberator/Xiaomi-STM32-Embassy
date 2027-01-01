//! Exercise the same nonblocking engine with each transport contract.
//! Frame and answer values are synthetic. No elapsed time advances implicitly.

use Kind::{H42, H43, H44};
use drv_pms::{CoarseIndex, Driver, Kind, Line, Reading, State, encode};

const VERSION: &[u8] = &[0x11, 0x01, 0x1e, 0xd0];
const SERIAL: &[u8] = &[0x11, 0x01, 0x1f, 0xcf];
const CALIBRATION: &[u8] = &[0x11, 0x01, 0x07, 0xe7];
const WAKE: &[u8] = &[0x43, 0x4d, 0xe4, 0, 1, 1, 0x75];
const SLEEP: &[u8] = &[0x43, 0x4d, 0xe4, 0, 0, 1, 0x74];
const SERIAL_BYTES: &[u8] = &[0, 1, 0, 2, 0, 3, 0, 4, 0, 5];

fn receiver(pulse: Option<u16>) -> Driver {
    Driver::new(pulse)
}

fn frame(sensor: &mut Driver, at: u64, kind: Kind, pm25: u16) -> drv_pms::Sample {
    feed(sensor, at, &encode(Reading::new(kind, pm25))).unwrap()
}

fn feed(sensor: &mut Driver, at: u64, bytes: &[u8]) -> Option<drv_pms::Sample> {
    let mut sample = None;
    for &byte in bytes {
        if let Some(new) = sensor.push(at, byte) {
            assert!(sample.is_none());
            sample = Some(new);
        }
    }
    sample
}

fn reply(cmd: u8, data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x16, 1 + data.len() as u8, cmd];
    bytes.extend_from_slice(data);
    let sum = bytes.iter().fold(0u8, |a, b| a.wrapping_add(*b));
    bytes.push(sum.wrapping_neg());
    bytes
}

fn send(sensor: &mut Driver, at: u64, expected: &[u8]) {
    let action = sensor.poll(at);
    assert_eq!(action.send, Some(expected));
    assert_eq!(action.hold, Some(true));
    assert_eq!(sensor.last_tx(), None);
    assert_eq!(sensor.poll(at).send, None, "pending TX must never repeat");
    sensor.transmitted(at, true);
    assert_eq!(sensor.last_tx(), Some(true));
}

fn complete_id(sensor: &mut Driver, at: u64, coefficient: u8) {
    for (i, request, response) in [
        (0, VERSION, &b"PM V3.01.1.01"[..]),
        (1, SERIAL, SERIAL_BYTES),
        (2, CALIBRATION, &[coefficient][..]),
    ] {
        let start = at + i * 100;
        send(sensor, start, request);
        assert!(feed(sensor, start + 75, &reply(request[2], response)).is_none());
    }
    send(sensor, at + 300, WAKE);
}

#[test]
fn first_measurement_precedes_identity_and_recovery_needs_a_later_frame() {
    for pulse in [None, Some(1000), Some(1100)] {
        let mut sensor = Driver::new(pulse);
        assert_eq!(sensor.state(), State::Listening);
        assert_eq!(sensor.last_ms(), None);
        let first = frame(&mut sensor, 10, H43, 300);
        assert!(first.identify && first.first);
        assert_eq!((first.at_ms, first.pm25), (10, 300));
        assert_eq!(sensor.state(), State::Identifying);
        complete_id(&mut sensor, 10, 115);
        assert_eq!(
            sensor.identity().version.unwrap().as_bytes(),
            b"PM V3.01.1.01"
        );
        assert_eq!(sensor.identity().serial, Some([1, 2, 3, 4, 5]));
        assert_eq!(sensor.identity().calibration, Some(115));
        assert_eq!(sensor.last_ms(), Some(10));
        assert_eq!(sensor.state(), State::Waking);
        // A sample queued before the end of Wake is still usable data.
        assert_eq!(frame(&mut sensor, 300, H43, 2300).pm25, 2000);
        assert_eq!(sensor.state(), State::Waking);
        let next = frame(&mut sensor, 600, H43, 300);
        assert_eq!((next.at_ms, next.pm25), (600, 260));
        assert_eq!(sensor.state(), State::Streaming);
        assert_eq!(sensor.poll(20_000), Line::default());
    }
}

#[test]
fn late_wrong_truncated_and_corrupt_replies_never_supply_calibration() {
    let mut sensor = receiver(None);
    frame(&mut sensor, 10, H43, 2300);
    send(&mut sensor, 11, VERSION);
    feed(&mut sensor, 12, &reply(0x1e, b"PM V3"));
    feed(&mut sensor, 13, &reply(0x07, &[125]));
    feed(&mut sensor, 511, &reply(0x1e, b"PM V3.01.1.01"));
    assert_eq!(sensor.identity(), Default::default());
    send(&mut sensor, 511, SERIAL);
    let serial = reply(0x1f, SERIAL_BYTES);
    feed(&mut sensor, 525, &serial[..10]);
    sensor.uart_error();
    feed(&mut sensor, 526, &serial[10..]);
    assert_eq!(sensor.poll(1010).send, None);
    send(&mut sensor, 1011, CALIBRATION);
    feed(&mut sensor, 1012, &serial);
    let mut corrupt = reply(0x07, &[115]);
    corrupt[4] ^= 1;
    feed(&mut sensor, 1013, &corrupt);
    feed(&mut sensor, 1020, &reply(7, &[115, 7]));
    feed(&mut sensor, 1030, &reply(7, &[151]));
    feed(&mut sensor, 1040, &reply(7, &[69]));
    assert_eq!(sensor.poll(1510).send, None);
    send(&mut sensor, 1511, WAKE);
    assert_eq!(sensor.identity(), Default::default());
    assert_eq!(sensor.stats().uart_errors, 1);
    assert_eq!(frame(&mut sensor, 1900, H43, 2300).pm25, 2300);
}

#[test]
fn a_partial_identity_preserves_only_valid_replies_and_range_endpoints() {
    for coefficient in [70, 150] {
        let mut sensor = receiver(None);
        frame(&mut sensor, 0, H43, 300);
        send(&mut sensor, 0, VERSION);
        send(&mut sensor, 500, SERIAL);
        send(&mut sensor, 1000, CALIBRATION);
        feed(&mut sensor, 1499, &reply(7, &[coefficient]));
        send(&mut sensor, 1500, WAKE);
        let id = sensor.identity();
        assert_eq!(
            (id.version, id.serial, id.calibration),
            (None, None, Some(coefficient))
        );
        assert_eq!(
            frame(&mut sensor, 1550, H43, 301).pm25,
            30100 / u16::from(coefficient)
        );
    }
}

#[test]
fn unanswered_identity_attempts_wake_before_the_qualified_pulse() {
    for pulse in [None, Some(1000), Some(1100)] {
        let mut sensor = receiver(pulse);
        frame(&mut sensor, 0, H43, 0);
        for (at, command) in [
            (0, VERSION),
            (500, SERIAL),
            (1000, CALIBRATION),
            (1500, WAKE),
        ] {
            send(&mut sensor, at, command);
        }
        assert_eq!(sensor.poll(2599).hold, Some(true));
        let recovery = sensor.poll(2600);
        assert_eq!(recovery.hold, pulse.map(|_| false));
        if let Some(duration) = pulse {
            let end = 2600 + u64::from(duration);
            assert_eq!(sensor.state(), State::Recovering);
            assert_eq!(sensor.poll(end - 1).hold, Some(false));
            assert_eq!(sensor.poll(end).hold, Some(true));
            assert_eq!(sensor.poll(end + 1100), Line::default());
        }
        assert_eq!(sensor.state(), State::Silent);
        assert_eq!(sensor.poll(60_000), Line::default());
        assert_eq!(sensor.last_ms(), Some(0));
        assert_eq!(frame(&mut sensor, 60_100, H43, 0).pm25, 0);
        assert_eq!(sensor.state(), State::Streaming);
        assert_eq!(sensor.poll(70_000), Line::default());
    }
}

#[test]
fn a_delayed_pin_write_still_delivers_the_full_recovery_interval() {
    for duration in [1001u16, 1101] {
        let mut sensor = receiver(Some(duration));
        frame(&mut sensor, 0, H43, 0);
        for (at, command) in [
            (0, VERSION),
            (500, SERIAL),
            (1000, CALIBRATION),
            (1500, WAKE),
        ] {
            send(&mut sensor, at, command);
        }
        assert_eq!(sensor.poll(2600).hold, Some(false));
        sensor.control_fell(2603);
        let release = 2603 + u64::from(duration);
        assert_eq!(sensor.poll(release - 1).hold, Some(false));
        assert_eq!(sensor.poll(release).hold, Some(true));
        assert_eq!(sensor.last_ms(), Some(0));
    }
}

#[test]
fn a_valid_measurement_after_the_pulse_confirms_recovery() {
    let mut sensor = receiver(Some(1000));
    frame(&mut sensor, 0, H43, 100);
    complete_id(&mut sensor, 0, 115);
    assert_eq!(sensor.poll(1400).hold, Some(false));
    assert_eq!(sensor.poll(2400).hold, Some(true));
    assert_eq!(sensor.state(), State::Recovering);
    assert_eq!(frame(&mut sensor, 2500, H43, 115).pm25, 100);
    assert_eq!(sensor.state(), State::Streaming);
}

#[test]
fn streaming_continues_through_timeouts_without_repeated_identification() {
    let mut sensor = receiver(Some(1100));
    frame(&mut sensor, 0, H43, 99);
    for (i, command) in [VERSION, SERIAL, CALIBRATION, WAKE].into_iter().enumerate() {
        let at = i as u64 * 500;
        send(&mut sensor, at, command);
        feed(&mut sensor, at + 5, &[0x16, 0x35, 0x0b, 0x01]);
        let observed = frame(&mut sensor, at + 45, H43, i as u16);
        assert_eq!(observed.pm25, i as u16);
        assert!(!observed.identify);
        assert_eq!(sensor.last_ms(), Some(at + 45));
    }
    assert_eq!(sensor.state(), State::Streaming);
    assert_eq!(sensor.poll(2600), Line::default());
    assert_eq!(sensor.stats().valid, 5);
}

#[test]
fn a_command_reply_inside_a_measurement_is_never_an_answer() {
    let mut sensor = receiver(None);
    frame(&mut sensor, 0, H43, 0);
    send(&mut sensor, 1, VERSION);
    send(&mut sensor, 501, SERIAL);
    send(&mut sensor, 1001, CALIBRATION);
    // A truncated answer precedes a real measurement containing bytes
    // that would be a valid calibration reply if read out of context.
    feed(&mut sensor, 1002, &[0x16, 0x0f, 0x7e]);
    let mut packet = encode(Reading::new(H43, 42));
    packet[8..13].copy_from_slice(&reply(7, &[115]));
    repair_sum(&mut packet);
    assert_eq!(feed(&mut sensor, 1050, &packet).unwrap().pm25, 42);
    assert_eq!(sensor.identity().calibration, None);
    assert_eq!(sensor.poll(1070).send, None);
}

fn repair_sum(packet: &mut [u8; 32]) {
    let sum = packet[..30].iter().copied().map(u16::from).sum::<u16>();
    packet[30..].copy_from_slice(&sum.to_be_bytes());
}

#[test]
fn failed_uart_writes_are_distinct_from_replies_and_successful_recovery() {
    let mut sensor = receiver(None);
    frame(&mut sensor, 0, H43, 100);
    for (i, command) in [VERSION, SERIAL, CALIBRATION, WAKE].into_iter().enumerate() {
        let at = i as u64 * 10;
        assert_eq!(sensor.poll(at).send, Some(command));
        sensor.transmitted(at, false);
        assert_eq!(sensor.last_tx(), Some(false));
        feed(&mut sensor, at + 1, &reply(command[2], &[115]));
    }
    assert_eq!(sensor.identity(), Default::default());
    assert_eq!(sensor.state(), State::Waking);
    assert_eq!(sensor.poll(1130), Line::default());
    assert_eq!(sensor.state(), State::Silent);
}

#[test]
fn the_same_header_with_a_new_version_byte_requires_a_new_identity() {
    let mut sensor = receiver(None);
    frame(&mut sensor, 0, H43, 2300);
    complete_id(&mut sensor, 0, 115);
    assert_eq!(frame(&mut sensor, 400, H43, 2300).pm25, 2000);
    let mut packet = encode(Reading::new(H43, 2300));
    packet[28] = 0x81;
    repair_sum(&mut packet);
    for i in 1..=3 {
        let observation = feed(&mut sensor, 400 + i * 100, &packet).unwrap();
        assert_eq!(sensor.identity(), Default::default());
        assert_eq!(observation.pm25, 2300);
        assert_eq!(
            (observation.changed, observation.identify),
            (i == 3, i == 3)
        );
    }
    complete_id(&mut sensor, 700, 100);
    assert_eq!(feed(&mut sensor, 1100, &packet).unwrap().pm25, 2300);
    assert!(
        sensor.identify(),
        "same-signature exchanges need an explicit request"
    );
    assert_eq!(sensor.identity(), Default::default());
}

#[test]
fn confirmed_swap_during_a_question_cancels_the_dialogue_and_its_recovery() {
    let mut sensor = receiver(Some(1100));
    frame(&mut sensor, 0, H43, 100);
    send(&mut sensor, 0, VERSION);
    for i in 1..=3 {
        assert_eq!(frame(&mut sensor, 10 * i, H44, 80).changed, i == 3);
    }
    feed(&mut sensor, 100, &reply(0x1e, b"PM V3.01.1.01"));
    assert_eq!(sensor.identity(), Default::default());
    assert_eq!(sensor.poll(5000), Line::default());
    assert_eq!(sensor.state(), State::Streaming);
}

#[test]
fn an_active_diagnostic_cannot_feed_measurements_or_preempt_identification() {
    let mut sensor = receiver(None);
    assert!(sensor.suspend());
    assert!(!sensor.suspend());
    let bytes = encode(Reading::new(H43, 100));
    assert!(feed(&mut sensor, 0, &bytes).is_none());
    sensor.resume();
    assert_eq!(sensor.state(), State::Listening);
    assert_eq!(sensor.last_ms(), None);
    sensor.set_identification_enabled(false);
    assert!(!frame(&mut sensor, 100, H43, 25).identify);
    assert_eq!(sensor.poll(101), Line::default());
    assert!(sensor.suspend());
    assert!(feed(&mut sensor, 110, &bytes).is_none());
    assert_eq!(sensor.last_ms(), Some(100));
    sensor.resume();
    send(&mut sensor, 200, WAKE);
    assert!(frame(&mut sensor, 300, H43, 25).identify);
    assert!(!sensor.suspend());
    assert!(!sensor.wake());
    assert!(!sensor.recover());
}

#[test]
fn sleep_preempts_recovery_and_stops_a_diagnostic_until_the_next_wake() {
    let mut sensor = receiver(Some(1000));
    frame(&mut sensor, 10, H43, 25);
    send(&mut sensor, 11, VERSION);
    sensor.set_active(false);
    assert_eq!(sensor.state(), State::Sleeping);
    send(&mut sensor, 12, SLEEP);
    assert!(!sensor.suspend());
    sensor.set_active(false);
    assert_eq!(sensor.poll(1000), Line::default());
    sensor.set_active(true);
    send(&mut sensor, 1010, WAKE);
    frame(&mut sensor, 1200, H43, 25);
    assert!(sensor.suspend());
    sensor.set_active(false);
    sensor.resume();
    assert_eq!(sensor.state(), State::Sleeping);
    send(&mut sensor, 1210, SLEEP);
}

#[test]
fn h42_wake_is_explicit_and_unqualified_lines_are_never_pulsed() {
    let mut sensor = receiver(None);
    assert!(!sensor.wake());
    frame(&mut sensor, 10, H42, 0);
    assert!(!sensor.recover());
    sensor.set_active(false);
    assert_eq!(sensor.poll(20), Line::default());
    sensor.set_active(true);
    assert_eq!(sensor.poll(30), Line::default());
    assert!(sensor.wake());
    send(&mut sensor, 35, &[0x42, 0x4d, 0xe4, 0, 1, 1, 0x74]);
    assert_eq!(sensor.poll(2000), Line::default());
    assert_eq!(sensor.state(), State::Silent);
}

#[test]
fn diagnostic_frame_includes_actual_header_length_metadata_and_checksum() {
    let mut sensor = Driver::new(None);
    let mut packet = encode(Reading::new(H44, 20));
    packet[9] = 80;
    packet[11] = 8;
    packet[28] = 0x83;
    packet[29] = 1;
    repair_sum(&mut packet);
    let sample = feed(&mut sensor, 50, &packet).unwrap();
    assert_eq!(sample.coarse.map(CoarseIndex::get), Some(39));
    assert_eq!(sensor.frame(), Some(&packet));
    assert_eq!(sensor.last_ms(), Some(50));
    let mut corrupt = packet;
    corrupt[31] ^= 1;
    assert_eq!(feed(&mut sensor, 60, &corrupt), None);
    corrupt[3] = 0;
    assert_eq!(feed(&mut sensor, 70, &corrupt), None);
    assert_eq!(sensor.frame(), Some(&packet));
    assert_eq!(sensor.last_ms(), Some(50));
    let stats = sensor.stats();
    assert_eq!(
        (stats.valid, stats.checksum, stats.length, stats.resync),
        (1, 1, 1, 2)
    );
}

#[test]
fn capability_evidence_is_separate_from_nonzero_words_and_compatibility_fields() {
    for kind in [H42, H43, H44] {
        let mut words = [5; 13];
        words[12] = 0;
        let r = Reading::from_words(kind, words);
        assert_eq!(r.compatibility_pm10(), (kind != H43).then_some(5));
        assert_eq!(r.compatibility_pm1(), (kind != H43).then_some(5));
        assert_eq!(r.physical_pm10(), (kind == H42).then_some(5));
        assert_eq!(r.physical_pm1(), (kind == H42).then_some(5));
        assert_eq!(r.counts(), (kind == H42).then_some([5; 6]));
        assert_eq!(r.fan_speed(), (kind == H42).then_some(5));
        assert_eq!(CoarseIndex::from_frame(&r).is_some(), kind == H44);
    }
    let zero = Reading::new(H42, 0);
    assert_eq!(zero.physical_pm10(), Some(0));
    assert_eq!(zero.counts(), Some([0; 6]));
}

#[test]
fn the_binary_serial_can_contain_an_apparent_measurement_prefix() {
    let mut sensor = receiver(None);
    frame(&mut sensor, 0, H43, 0);
    send(&mut sensor, 0, VERSION);
    send(&mut sensor, 500, SERIAL);
    let bytes = [0x43, 0x4d, 0, 0x1c, 0x16, 4, 5, 6, 7, 8];
    feed(&mut sensor, 530, &reply(0x1f, &bytes));
    assert_eq!(
        sensor.identity().serial,
        Some([0x434d, 0x001c, 0x1604, 0x0506, 0x0708])
    );
    send(&mut sensor, 540, CALIBRATION);
    feed(&mut sensor, 560, &reply(7, &[125]));
    assert_eq!(sensor.identity().calibration, Some(125));
}

#[test]
fn a_truncated_unrelated_reply_cannot_hide_a_later_identity_answer() {
    let mut sensor = receiver(None);
    frame(&mut sensor, 0, H43, 0);
    send(&mut sensor, 0, VERSION);
    feed(&mut sensor, 10, &[0x16, 0x35, 0x0b, 0]);
    feed(&mut sensor, 20, &reply(0x1e, b"PM V3.01.1.01"));
    assert_eq!(
        sensor.identity().version.unwrap().as_bytes(),
        b"PM V3.01.1.01"
    );
    send(&mut sensor, 25, SERIAL);
    feed(&mut sensor, 30, &[0x16, 0x35, 0x1f]);
    feed(&mut sensor, 50, &reply(0x1f, SERIAL_BYTES));
    assert_eq!(sensor.identity().serial, Some([1, 2, 3, 4, 5]));
}

#[test]
fn only_the_first_valid_frame_of_an_h43_sensor_asks_for_its_identity() {
    let good = encode(Reading::new(Kind::H43, 55));
    let mut bad = good;
    bad[31] ^= 1;
    let mut rx = Driver::new(None);
    for byte in bad {
        assert_eq!(rx.push(0, byte), None);
    }
    for (at, identify) in [(1, true), (3, false)] {
        let sample = good.into_iter().find_map(|byte| rx.push(at, byte)).unwrap();
        assert_eq!(sample.identify, identify);
    }
}

#[test]
fn another_kind_counts_after_three_frames_in_a_row() {
    let run = |kinds: &[Kind]| -> Vec<(bool, bool)> {
        let mut rx = Driver::new(None);
        kinds
            .iter()
            .map(|&k| {
                let frame = encode(Reading::new(k, 20));
                let s = frame.into_iter().find_map(|byte| rx.push(1, byte)).unwrap();
                (s.changed, s.identify)
            })
            .collect()
    };
    const NO: (bool, bool) = (false, false);
    // From H43 to H44 and back: identified at the start and after the return.
    assert_eq!(
        run(&[H43, H43, H44, H44, H44, H44, H43, H43, H43, H43]),
        [
            (false, true),
            NO,
            NO,
            NO,
            (true, false),
            NO,
            NO,
            NO,
            (true, true),
            NO
        ]
    );
    // Odd frames, in between or of different kinds, change nothing.
    assert!(
        run(&[H44, H43, H43, H44, H43, H43, H42, H43, H44])
            .iter()
            .all(|r| *r == NO)
    );
    // A wrong first frame does not stick.
    assert_eq!(run(&[H42, H43, H43, H43])[3], (true, true));
}

#[test]
fn a_partial_measurement_cannot_bridge_either_edge_of_a_recovery_pulse() {
    for before_low in [true, false] {
        let mut sensor = receiver(Some(1000));
        frame(&mut sensor, 0, H43, 42);
        complete_id(&mut sensor, 0, 115);
        let sample = encode(Reading::new(H43, 2300));
        if before_low {
            feed(&mut sensor, 1399, &sample[..10]);
        }
        assert_eq!(sensor.poll(1400).hold, Some(false));
        if !before_low {
            feed(&mut sensor, 2399, &sample[..10]);
        }
        assert_eq!(sensor.poll(2400).hold, Some(true));
        assert_eq!(feed(&mut sensor, 2401, &sample[10..]), None);
        assert_eq!(sensor.state(), State::Recovering);
        assert_eq!(sensor.last_ms(), Some(0));
        assert_eq!(feed(&mut sensor, 2500, &sample).unwrap().pm25, 2000);
        assert_eq!(sensor.state(), State::Streaming);
    }
}
