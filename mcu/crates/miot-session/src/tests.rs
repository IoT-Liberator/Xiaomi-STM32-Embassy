//! Exercise the standard numeric protocol without a board, UART or simulator.
use super::{Fields, Frame, Identity, Link, Properties, Reports, Value, code, numeric};

const PROFILE: Identity = Identity {
    model: "test.unit",
    version: "0012",
    ble: (123, 4),
};

#[derive(Clone, Default)]
struct Unit {
    cloud: bool,
    power: bool,
    event: bool,
}

impl Properties for Unit {
    fn model(&self) -> &'static str {
        PROFILE.model
    }

    fn set_cloud(&mut self, connected: bool) {
        self.cloud = connected;
    }

    fn action(&mut self, siid: u16, aiid: u16) -> Result<(), i32> {
        match (siid, aiid) {
            (2, 1) => Ok(()),
            (2, _) => Err(code::UNKNOWN),
            _ => Err(code::NO_HANDLER),
        }
    }

    fn take_event(&mut self) -> Option<(u16, u16)> {
        core::mem::take(&mut self.event).then_some((8, 4))
    }

    fn report_fields(&self) -> Fields {
        &[(2, 1)]
    }

    fn read_numeric(&self, _: u16, _: u16) -> Result<Value, i32> {
        Ok(Value::Bool(self.power))
    }

    fn write_numeric(&mut self, siid: u16, piid: u16, value: Value) -> Result<(), i32> {
        let (2, 1, Value::Bool(power)) = (siid, piid, value) else {
            return Err(code::NO_HANDLER);
        };
        self.power = power;
        Ok(())
    }
}

#[test]
fn action_statuses_and_a_zero_mask_set_remain_distinct() {
    let mut unit = Unit::default();
    for (command, bytes, accepted) in [
        ("down action 2 1", "result 2 1 0\r", false),
        ("down action 2 9", "result\r", false),
        ("down action 9 2", "result -4006\r", false),
        ("down set_properties 9 2 1", "result -4006\r", false),
        (
            "down set_properties 9 2 1 2 1 true",
            "result 9 2 -4006 2 1 0\r",
            true,
        ),
        ("down get_properties 2 1", "result 2 1 0 true\r", false),
    ] {
        let frame = numeric::reply(command, &mut unit, &PROFILE).unwrap();
        assert_eq!(frame.as_bytes(), bytes.as_bytes());
        assert_eq!(frame.accepted_set(), accepted);
        assert_eq!(frame.field_mask(), 0);
    }
}

#[test]
fn network_query_and_notifications_keep_separate_acknowledgements() {
    let mut link = Link::new(PROFILE);
    let mut unit = Unit::default();
    let mut reports = Reports::new(&unit);
    fn send(
        link: &mut Link,
        reports: &mut Reports<Unit>,
        unit: &mut Unit,
        now: u64,
        line: &[u8],
    ) -> Option<Frame> {
        let (last, rest) = line.split_last().unwrap();
        for &byte in rest {
            assert!(reports.receive(link, byte, now, unit).is_none());
        }
        reports.receive(link, *last, now, unit)
    }
    assert_eq!(link.poll(0).unwrap().as_bytes(), b"model test.unit\r");
    for expected in [
        b"mcu_version 0012\r".as_slice(),
        b"ble_config set 123 0004\r",
        b"net\r",
    ] {
        assert_eq!(
            send(&mut link, &mut reports, &mut unit, 1, b"ok\r")
                .unwrap()
                .as_bytes(),
            expected
        );
    }
    assert!(send(&mut link, &mut reports, &mut unit, 2, b"cloud\r").is_none());
    assert!(unit.cloud);
    unit.event = true;
    unit.power = true;
    for (now, line) in [
        (202, b"down MIIO_net_change local\r".as_slice()),
        (1202, b"down none\r"),
    ] {
        assert_eq!(link.poll(now).unwrap().as_bytes(), b"get_down\r");
        let event = send(&mut link, &mut reports, &mut unit, now, line).unwrap();
        assert_eq!(event.as_bytes(), b"event_occured 8 4\r");
    }
    assert!(!unit.cloud);
    assert!(send(&mut link, &mut reports, &mut unit, 1203, b"ok\r").is_none());
    assert_eq!(link.poll(1403).unwrap().as_bytes(), b"get_down\r");
    let report = send(&mut link, &mut reports, &mut unit, 1404, b"down none\r").unwrap();
    assert_eq!(report.as_bytes(), b"properties_changed 2 1 true\r");
}

#[test]
fn the_builder_rejects_embedded_terminators_before_transmission() {
    use super::wire::Line;
    use core::fmt::Write;
    for text in ["ok\rdown none", "bad\nline", "\r\n"] {
        assert!(Line::from_line(text).is_none());
        let mut line = Line::new();
        line.write_str("model test").unwrap();
        assert!(line.write_str(text).is_err());
        assert_eq!(line.finish().as_bytes(), b"model test\r");
    }
}

#[test]
fn an_unacknowledged_return_to_the_baseline_still_needs_delivery() {
    let mut unit = Unit::default();
    let mut reports = Reports::new(&unit);
    for power in [true, false, false] {
        unit.power = power;
        let reply = reports
            .numeric_changes(&unit, unit.report_fields(), Unit::read_numeric)
            .unwrap();
        let expected = if power {
            "properties_changed 2 1 true\r"
        } else {
            "properties_changed 2 1 false\r"
        };
        assert_eq!(reply.as_bytes(), expected.as_bytes());
    }
}

#[test]
fn half_duplex_reuses_the_line_without_consuming_a_stalled_byte() {
    let mut link = Link::new(PROFILE);
    let frame = super::wire::Line::from_line(&"a".repeat(miio_device::LINE_MAX)).unwrap();
    link.queue_reply(&frame);
    for &expected in frame.as_bytes() {
        assert!(link.transmitting(|sent| {
            assert_eq!(sent, expected);
            false
        }));
        assert!(link.transmitting(|sent| {
            assert_eq!(sent, expected);
            true
        }));
    }
    assert!(!link.transmitting(|_| true));
    assert!(link.poll(0).unwrap().as_bytes().starts_with(b"model "));
    let mut unit = Unit::default();
    for &byte in b"ok" {
        assert!(link.receive(byte, 1, &mut unit).is_none());
    }
    assert!(link.receive(b'\r', 1, &mut unit).is_some());
}

#[test]
fn restoring_one_preference_preserves_live_and_unacknowledged_changes() {
    let mut reports = Reports::new(&[false, false]);
    let read =
        |state: &[bool; 2], _, property: u16| Ok(Value::Bool(state[usize::from(property - 1)]));
    let fields = &[(2, 1), (6, 2)];
    let sent = reports
        .numeric_changes(&[true, false], fields, read)
        .unwrap();
    assert_eq!(sent.as_bytes(), b"properties_changed 2 1 true\r");
    // The operator powered off again, and the startup read has just supplied
    // the second preference. Only power may be outstanding on the radio.
    reports.restore_baseline(|state| state[1] = true);
    let next = reports
        .numeric_changes(&[false, true], fields, read)
        .unwrap();
    assert_eq!(next.as_bytes(), b"properties_changed 2 1 false\r");
}

#[test]
fn timed_receiver_discards_corrupt_delayed_or_oversize_set_before_resynchronizing() {
    let mut link = Link::new(PROFILE);
    let mut unit = Unit::default();
    let receive = |link: &mut Link, unit: &mut Unit, now, bytes: &[u8]| {
        bytes.iter().find_map(|&byte| link.receive(byte, now, unit))
    };
    assert!(link.poll(0).is_some());
    for _ in 0..3 {
        assert!(receive(&mut link, &mut unit, 1, b"ok\r").is_some());
    }
    assert!(receive(&mut link, &mut unit, 2, b"cloud\r").is_none());
    assert_eq!(link.poll(202).unwrap().as_bytes(), b"get_down\r");
    const SET: &[u8] = b"down set_properties 2 1 true";
    for tail in [b"\0\r".as_slice(), b"\n\r"] {
        assert!(receive(&mut link, &mut unit, 204, SET).is_none());
        assert!(receive(&mut link, &mut unit, 205, tail).is_none());
        assert!(!unit.power);
    }
    let mut line = [b' '; 511];
    line[..SET.len()].copy_from_slice(SET);
    assert!(receive(&mut link, &mut unit, 300, &line).is_none());
    assert!(receive(&mut link, &mut unit, 301, b" \r").is_none());
    assert!(!unit.power);

    assert!(receive(&mut link, &mut unit, 308, SET).is_none());
    assert_eq!(link.poll(1202).unwrap().as_bytes(), b"get_down\r");
    assert!(receive(&mut link, &mut unit, 1203, b"\r").is_none());
    assert!(!unit.power);
    // This dialect consumes LF while its receive buffer is empty.
    assert!(receive(&mut link, &mut unit, 1204, b"\n\n").is_none());
    assert!(receive(&mut link, &mut unit, 1204, &line).is_none());
    assert!(!unit.power);
    let reply = receive(&mut link, &mut unit, 1250, b"\r").unwrap();
    assert_eq!(reply.as_bytes(), b"result 2 1 0\r");
    assert!(unit.power);
}
