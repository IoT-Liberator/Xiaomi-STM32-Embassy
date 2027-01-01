//! Drive the same nonblocking monitor with a synthetic UART. No radio
//! transaction in these tests can supply an authenticated local origin.
use drv_pms::{Kind, Reading, State, encode};
use particle_diagnostics::{
    Monitor,
    Origin::{self, AuthorizedLocal, Radio},
};

const LOCAL: Origin = AuthorizedLocal { until_ms: 90_000 };
const QUERY: &[u8] = &[1, 0, 0, 0, 1, 100, 0, 0x11, 2, 0x0b, 7, 0xdb];
const PASSIVE: &[u8] = &[1, 0, 0, 0, 0, 0x60, 0xea];
const ACK: &[u8] = &[0x16, 2, 0x0b, 7, 0xd6];

fn sensor() -> Monitor {
    Monitor::new(None)
}
fn frame(kind: Kind) -> [u8; 32] {
    encode(Reading::new(kind, 30))
}
fn get(m: &Monitor, now: u64, piid: u16) -> Vec<u8> {
    let mut bytes = [0; 60];
    let n = m.read(now, piid, &mut bytes);
    bytes[..n].to_vec()
}
fn word(data: &[u8]) -> u32 {
    u32::from_le_bytes(data[..4].try_into().unwrap())
}
fn select(m: &mut Monitor, at: u64, id: u32, pos: u32) -> bool {
    let mut req = vec![];
    req.extend(id.to_le_bytes());
    req.push(0);
    req.extend(pos.to_le_bytes());
    m.write(at, LOCAL, 45, &req)
}
fn drain(m: &mut Monitor, at: u64) -> Vec<u8> {
    let mut data = vec![];
    loop {
        assert!(select(m, at, 1, data.len() as u32));
        let page = get(m, at, 44);
        assert_eq!(get(m, at, 44), page);
        assert_eq!(word(&page), 1);
        assert_eq!(word(&page[4..]) as usize, data.len());
        assert_eq!(page[12] as usize, page.len() - 14);
        data.extend_from_slice(&page[14..]);
        if page[13] == 0 {
            break;
        }
        assert_eq!(page[13], 2);
    }
    data
}
fn start(m: &mut Monitor) {
    assert!(m.write(10, LOCAL, 43, QUERY));
    assert_eq!(get(m, 10, 41)[4], 1);
    assert_eq!(m.poll(10, true, false).write.unwrap().bytes(), &QUERY[7..]);
    assert!(m.write(11, LOCAL, 43, QUERY));
    assert!(m.poll(11, true, false).write.is_none());
    m.transmitted(15, true);
    assert_eq!(get(m, 15, 41)[4..7], [2, 1, 1]);
}

#[test]
fn no_radio_write_can_authorize_transmission_or_abort_a_local_operation() {
    let mut m = sensor();
    assert_eq!(get(&m, 0, 40)[..4], [1, 1, 41, 46]);
    assert_eq!(get(&m, 0, 41)[4], 0);
    for cmd in 1..=6 {
        let mut req = QUERY.to_vec();
        req[4] = cmd;
        if cmd != 1 {
            req.truncate(7);
            req[5] = 0;
        }
        assert!(!m.write(0, Radio, 43, &req));
        assert!(m.poll(0, true, false).write.is_none());
    }
    for n in 0..8 {
        assert!(!m.write(0, LOCAL, 43, &QUERY[..n]));
    }
    assert!(!m.write(0, LOCAL, 43, &[1; 49]));
    assert!(!m.write(1, AuthorizedLocal { until_ms: 1 }, 43, QUERY));
    start(&mut m);
    assert!(!m.write(16, Radio, 45, &[1, 0, 0, 0, 1, 0, 0, 0, 0]));
    assert!(!m.write(16, Radio, 43, QUERY));
    assert!(!m.write(16, LOCAL, 43, PASSIVE));
    assert!(!select(&mut m, 16, 2, 0));
    assert!(!select(&mut m, 16, 1, 99));
}

#[test]
fn arbitrary_bytes_are_fragmented_without_parser_filtering_or_retransmission() {
    let mut m = sensor();
    let last = frame(Kind::H44);
    m.receive(1, &last).unwrap();
    start(&mut m);
    let response: Vec<u8> = (0..56).collect();
    let valid_but_not_air = frame(Kind::H43);
    for answer in [&response[..], ACK, &[0x16, 3, 7, 0xff], &valid_but_not_air] {
        assert!(m.receive(20, answer).is_none());
    }
    assert_eq!(m.driver().last_ms(), Some(1));
    assert_eq!(m.driver().frame(), Some(&last));
    assert_eq!(get(&m, 100, 41)[6], 3);
    assert!(m.poll(115, true, false).write.is_none());
    assert_eq!(get(&m, 115, 41)[4], 7);
    m.receive(120, &last).unwrap();
    m.poll(120, true, false);
    assert_eq!(get(&m, 120, 41)[4..7], [3, 1, 7]);
    let data = drain(&mut m, 125);
    let mut records = data.as_slice();
    for (direction, t, bytes) in [
        (1, 15, &QUERY[7..]),
        (0, 20, &response),
        (0, 20, ACK),
        (0, 20, &[0x16, 3, 7, 0xff]),
        (0, 20, &valid_but_not_air),
        (0, 120, &last),
    ] {
        assert_eq!(records[0], direction);
        assert_eq!(word(&records[1..]), t);
        assert_eq!(records[5] as usize, bytes.len());
        assert_eq!(&records[6..6 + bytes.len()], bytes);
        records = &records[6 + bytes.len()..];
    }
    assert!(records.is_empty());
    assert!(m.write(130, LOCAL, 43, QUERY));
    assert!(m.poll(130, true, false).write.is_none());
    let mut fresh = PASSIVE.to_vec();
    fresh[0] = 2;
    assert!(m.write(130, Radio, 43, &fresh));
    assert!(!m.write(130, LOCAL, 43, QUERY));
    assert_eq!(get(&m, 131, 44).len(), 14);
}

#[test]
fn unsolicited_air_during_normal_identity_is_kept_and_not_rejuvenated_by_a_read() {
    let mut m = sensor();
    assert!(m.write(1, Radio, 43, PASSIVE));
    let bytes = frame(Kind::H43);
    m.receive(2, &bytes[..31]);
    m.receive(8, &bytes[31..]).unwrap();
    assert_eq!(
        m.poll(9, true, false).write.unwrap().bytes(),
        [0x11, 1, 0x1e, 0xd0]
    );
    m.transmitted(12, true);
    m.receive(60, &bytes).unwrap();
    let mut bad = bytes;
    bad[31] ^= 1;
    m.receive(70, &bad);
    m.error(71, 3);
    let raw = get(&m, 5100, 42);
    assert_eq!(raw[0], 1);
    assert_eq!(word(&raw[1..]), 2);
    assert_eq!(word(&raw[5..]), 60);
    assert_eq!(&raw[9..], &bytes);
    let counters = get(&m, 5100, 46);
    assert_eq!(word(&counters[4..]), 1);
    assert_eq!(word(&counters[16..]), 1);
    assert_eq!(word(&counters[28..]), 5040);
    assert_eq!(word(&counters[32..]), 3);
    assert_eq!(m.driver().last_ms(), Some(60));
    assert!(drain(&mut m, 5100).windows(32).any(|s| s == bad));
}

#[test]
fn the_next_measurement_and_a_response_are_independent_outcomes() {
    for (response, resume, want) in [
        (true, true, 3),
        (true, false, 4),
        (false, true, 4),
        (false, false, 4),
    ] {
        let mut m = sensor();
        start(&mut m);
        if response {
            m.receive(40, ACK);
        }
        m.poll(115, true, false);
        if resume {
            m.receive(150, &frame(Kind::H43));
        }
        m.poll(5115, true, false);
        let status = get(&m, 5115, 41);
        assert_eq!(status[4], want);
        assert_eq!(status[6] & 2, 2 * u8::from(response));
    }
}

#[test]
fn expiry_abort_and_update_restore_receive_ownership_without_authorizing_more_tx() {
    for cause in 0..4 {
        let mut m = sensor();
        start(&mut m);
        if cause == 0 {
            assert!(m.write(17, LOCAL, 45, &[1, 0, 0, 0, 1, 0, 0, 0, 0]));
        }
        let at = if cause == 1 { 90_001 } else { 18 };
        assert!(m.poll(at, cause != 2, cause == 3).write.is_none());
        assert_eq!(get(&m, at, 41)[4], 6);
        assert_ne!(m.driver().state(), State::Suspended);
        m.poll(at + 1, true, false);
        assert!(m.receive(at + 10, &frame(Kind::H42)).is_some());
    }
}

#[test]
fn a_wrapped_capture_reports_the_first_intact_record_and_loss() {
    let mut m = sensor();
    assert!(m.write(0, Radio, 43, PASSIVE));
    for n in 0..200 {
        m.receive(n, &frame(Kind::H44));
    }
    m.poll(60000, true, false);
    let status = get(&m, 60000, 41);
    assert_eq!(status[4], 5);
    let dropped = word(&status[15..]);
    assert!(dropped > 0);
    assert_eq!(dropped % 38, 0);
    assert_eq!(word(&status[7..]), dropped);
    assert_eq!(word(&status[11..]), 7600);
    let frag = get(&m, 60000, 44);
    assert_eq!(frag[13], 3);
    assert_eq!(word(&frag[4..]), dropped);
    assert_eq!(&frag[20..52], &frame(Kind::H44));
    assert_eq!(word(&get(&m, 60000, 46)[20..]), dropped);
}

#[test]
fn incremental_sixty_second_capture_preserves_timestamps_across_wrap() {
    let mut m = sensor();
    let t = u64::from(u32::MAX) - 1000;
    assert!(m.write(t, Radio, 43, PASSIVE));
    for second in 0..60 {
        let now = t + second * 1000;
        for (i, byte) in frame(Kind::H44).into_iter().enumerate() {
            m.receive(now + i as u64, &[byte]);
        }
        let mut offset = (second * 38) as u32;
        let mut events = vec![];
        loop {
            assert!(select(&mut m, now, 1, offset));
            let part = get(&m, now, 44);
            assert_eq!(word(&part[4..]), offset);
            events.extend_from_slice(&part[14..]);
            offset += u32::from(part[12]);
            if part[13] == 0 {
                break;
            }
        }
        assert_eq!(events.len(), 38);
        assert_eq!(word(&events[1..]), (now + 31) as u32);
    }
    m.poll(t + 60_000, true, false);
    assert_eq!(get(&m, t + 60_000, 41)[4], 3);
    assert_eq!(word(&get(&m, t + 60_000, 46)[20..]), 0);
}

#[test]
fn a_query_waits_for_identification_and_never_uses_an_unqualified_gpio() {
    let mut m = sensor();
    m.receive(0, &frame(Kind::H43)).unwrap();
    assert!(!m.write(1, LOCAL, 43, &[1, 0, 0, 0, 5, 0, 0]));
    assert!(m.write(1, LOCAL, 43, QUERY));
    for at in [1, 501, 1001, 1501] {
        let action = m.poll(at, true, false);
        assert!(action.enabled);
        assert_ne!(action.write.unwrap().bytes(), &QUERY[7..]);
        m.transmitted(at, true);
    }
    m.poll(2601, true, false);
    assert_eq!(m.driver().state(), State::Silent);
    assert_eq!(
        m.poll(2602, true, false).write.unwrap().bytes(),
        &QUERY[7..]
    );
    m.transmitted(2607, true);
    m.receive(2610, ACK);
    assert_eq!(
        m.poll(2707, true, false).write.unwrap().bytes(),
        [0x43, 0x4d, 0xe4, 0, 1, 1, 0x75]
    );
    m.transmitted(2715, true);
    m.receive(2800, &frame(Kind::H44)).unwrap();
    m.poll(2800, true, false);
    assert_eq!(get(&m, 2800, 41)[4], 3);
}

#[test]
fn arbitrary_queries_never_escape_the_selected_particle_port() {
    for bytes in [
        &[0x11, 1, 0x1e, 0xd0][..],
        &[0x11, 2, 0xb, 7, 0xdb],
        &[0x11, 2, 0xb, 1, 0xe1],
        &[0x43, 0x4d, 0xe4, 0, 1, 1, 0x75],
        &[0xaa; 41],
    ] {
        let mut m = sensor();
        let data = [&QUERY[..7], bytes].concat();
        assert!(m.write(0, LOCAL, 43, &data));
        assert_eq!(m.poll(0, true, false).write.unwrap().bytes(), bytes);
        m.transmitted(10, false);
        m.receive(15, &frame(Kind::H44)).unwrap();
        m.poll(15, true, false);
        assert_eq!(get(&m, 15, 41)[4..7], [6, 1, 4]);
        assert_eq!(word(&get(&m, 15, 46)[36..]), 1);
    }
}

#[test]
fn an_authorized_measurement_can_precede_the_first_identity() {
    let mut m = sensor();
    assert!(m.write(0, LOCAL, 43, QUERY));
    let input = frame(Kind::H43);
    assert!(!m.receive(1, &input).unwrap().identify);
    assert_eq!(m.poll(2, true, false).write.unwrap().bytes(), &QUERY[7..]);
    m.transmitted(8, true);
    m.receive(14, ACK);
    assert_eq!(
        m.poll(108, true, false).write.unwrap().bytes(),
        [0x43, 0x4d, 0xe4, 0, 1, 1, 0x75]
    );
    m.transmitted(116, true);
    assert!(m.receive(200, &input).unwrap().identify);
    assert_eq!(
        m.poll(201, true, false).write.unwrap().bytes(),
        [0x11, 1, 0x1e, 0xd0]
    );
    assert_eq!(get(&m, 201, 41)[4], 3);
}

#[test]
fn explicit_identification_must_stop_at_abort_or_grant_expiry() {
    for abort in [false, true] {
        let mut m = sensor();
        m.receive(0, &frame(Kind::H43));
        for at in [0, 500, 1000, 1500] {
            assert!(m.poll(at, true, false).write.is_some());
            m.transmitted(at, true);
        }
        m.receive(1550, &frame(Kind::H43));
        let grant = AuthorizedLocal { until_ms: 1700 };
        assert!(m.write(1600, grant, 43, &[1, 0, 0, 0, 3, 0, 0]));
        assert_eq!(m.poll(1600, true, false).write.unwrap().bytes()[2], 0x1e);
        m.transmitted(1605, true);
        if abort {
            assert!(m.write(1610, grant, 45, &[1, 0, 0, 0, 1, 0, 0, 0, 0]));
        }
        let release = m.poll(if abort { 1610 } else { 1700 }, true, false);
        if let Some(packet) = release.write {
            assert_eq!(packet.bytes(), drv_pms::cubic::WAKE);
            m.transmitted(1710, true);
        }
        assert_eq!(get(&m, 1800, 41)[4], 6);
        for at in [2110, 2700, 3800] {
            assert!(m.poll(at, true, false).write.is_none());
        }
    }
}
#[test]
fn only_in_window_tx_completion_can_set_the_result_flag() {
    for at in [9, 20] {
        let mut m = sensor();
        m.receive(0, &frame(Kind::H43));
        assert!(m.poll(1, true, false).write.is_some());
        assert!(m.write(10, Radio, 43, &[1, 0, 0, 0, 0, 10, 0]));
        m.transmitted(at, true);
        assert_eq!(get(&m, 21, 41)[6], 0);
        assert_eq!(get(&m, 21, 44).len(), 14);
    }
}
#[test]
fn failed_uart_write_survives_silent_recovery() {
    let mut m = sensor();
    assert!(m.write(0, LOCAL, 43, QUERY));
    m.poll(0, true, false);
    m.transmitted(8, false);
    m.poll(5008, true, false);
    assert_eq!(get(&m, 5008, 41)[4..7], [6, 1, 0]);
}

#[test]
fn largest_diagnostic_write_is_bounded_and_only_the_authorized_owner_can_start_it() {
    let mut m = sensor();
    let mut command = QUERY[..7].to_vec();
    command.extend(0u8..42);
    assert!(!m.write(0, LOCAL, 43, &command));
    command.pop();
    assert!(!m.write(0, Radio, 43, &command));
    assert!(m.poll(1, true, false).write.is_none());
    assert!(m.write(2, LOCAL, 43, &command));
    let granted = m.poll(2, true, false).write.unwrap();
    assert_eq!(granted.bytes(), &command[7..]);
    assert_eq!(granted.bytes().len(), 41);
    assert!(m.poll(40, true, false).write.is_none());
}
