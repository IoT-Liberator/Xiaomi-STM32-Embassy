//! Feed exact UART bytes to the packed image. Check the factory property
//! and negotiated properties together, independent of the fan curve.
use super::{
    ask,
    dialogue::{self, Session},
    indexed,
    particle_uart::{self, checksum, measurement},
    power_on, reply, run, sensor_peer, start, ProductBoard, STACK_BASE,
};

#[path = "../harness/particle_domains.rs"]
mod particle_domains;

fn session<'a>(board: &'a mut ProductBoard, id: &str) -> Session<'a, ProductBoard> {
    let peer = sensor_peer(board, id);
    run(board, 3000);
    power_on(board);
    ask(board, "get_properties 91 1", "result 91 1 0 1");
    Session {
        board,
        peer,
        pulse_ms: None,
    }
}

fn h44(selector: u8) -> [u8; 32] {
    let mut frame = measurement(0x44, 0x80, 20);
    frame[8..10].copy_from_slice(&80u16.to_be_bytes());
    frame[10..12].copy_from_slice(&8u16.to_be_bytes());
    frame[29] = selector;
    checksum(&mut frame);
    frame
}

const CHANNELS: &str = "get_properties 3 4 91 11 91 15";
const DERIVED: &str = "result 3 4 0 20 91 11 0 80 91 15 0 39";
const DIRECT: &str = "result 3 4 0 20 91 11 0 80 91 15 0 8";
const EMPTY: &str = "result 3 4 -4004 91 11 -4004 91 15 -4004";
const SERIAL: &str = r#"result 91 13 0 "00000001000200030004""#;

profile_tests!(property_ranges);
fn property_ranges(id: &str) {
    let mut b = start(id);
    let stack = particle_uart::Stack::mark(&mut b.mcu, STACK_BASE, 0x2000_2000);
    let mut s = session(&mut b, id);
    let fine = "range_get 91 62 3 4 0";
    ask(s.board, fine, "result 91 62 -4004");
    for (header, max) in [(0x42, 999), (0x43, 65535), (0x44, 65535)] {
        s.send(&measurement(header, 0x80, u16::MAX));
        ask(
            s.board,
            "get_properties 3 4",
            &format!("result 3 4 0 {max}"),
        );
        ask(
            s.board,
            fine,
            &format!(r#"result 91 62 0 "1,3,4,0,0,{max},1,0""#),
        );
        particle_domains::check(header, |command| reply(s.board, command));
    }
    ask(s.board, "range_get 91 62 3 4 1", "result 91 62 -4003");
    ask(s.board, "range_get 91 62 3 4 2", "result 91 62 -4005");
    let temperature = "range_get 91 62 3 7 0";
    if indexed(id) {
        ask(
            s.board,
            temperature,
            r#"result 91 62 0 "1,3,7,0,-45,129,1,0""#,
        );
        s.board.sht4x.as_ref().unwrap().borrow_mut().corrupt_crc = true;
        run(s.board, 1200);
        ask(s.board, temperature, "result 91 62 -4004");
    } else {
        ask(s.board, temperature, "result 91 62 -4003");
    }
    run(s.board, 5100);
    ask(s.board, "get_properties 91 1", "result 91 1 0 1");
    ask(s.board, fine, "result 91 62 -4004");
    stack.report(id, &s.board.mcu);
}

profile_tests!(expiry);
fn expiry(id: &str) {
    let mut b = start(id);
    let mut s = session(&mut b, id);
    s.send(&h44(1));
    ask(s.board, CHANNELS, DERIVED);
    run(s.board, 3100);
    let mut corrupt = h44(0);
    corrupt[30] ^= 1;
    s.send(&corrupt);
    ask(s.board, CHANNELS, DERIVED);
    run(s.board, 2000);
    assert_eq!(reply(s.board, CHANNELS), EMPTY, "stale PM retained");
    s.send(&h44(0));
    ask(s.board, CHANNELS, DIRECT);
}

profile_tests!(cubic_identity);
fn cubic_identity(id: &str) {
    let mut b = start(id);
    let mut s = session(&mut b, id);
    let frame = measurement(0x43, 0x80, 230);
    s.send(&frame);
    s.answer(115);
    s.send(&frame);
    assert_eq!(
        reply(s.board, "get_properties 91 13"),
        SERIAL,
        "Cubic serial missing"
    );
    ask(
        s.board,
        CHANNELS,
        "result 3 4 0 200 91 11 -4004 91 15 -4004",
    );
    s.send(&h44(1));
    ask(s.board, CHANNELS, DERIVED);
    ask(s.board, "get_properties 91 13", "result 91 13 -4004");
}

profile_tests!(selector_layout);
fn selector_layout(id: &str) {
    let mut b = start(id);
    let mut s = session(&mut b, id);
    for (selector, expected) in [(0, DIRECT), (1, DERIVED), (0x10, DIRECT), (0x11, DERIVED)] {
        s.send(&h44(selector));
        assert_eq!(reply(s.board, CHANNELS), expected, "wrong H44 layout");
    }
    assert!(s.peer.sent().is_empty());
}

profile_tests!(reassembly);
fn reassembly(id: &str) {
    let mut b = start(id);
    let mut s = session(&mut b, id);
    let frame = h44(1);
    // Split the header, payload and checksum with a polling gap each.
    s.send(&[0x11, 0, 0x42, 0x44, 0xff]);
    s.send(&frame[..1]);
    s.send(&frame[1..16]);
    s.send(&frame[16..31]);
    ask(s.board, CHANNELS, EMPTY);
    s.send(&frame[31..]);
    ask(s.board, CHANNELS, DERIVED);
    let mut bad = h44(0);
    bad[1] = 0x4c;
    checksum(&mut bad);
    s.send(&bad);
    ask(s.board, CHANNELS, DERIVED);
    s.send(&h44(0));
    ask(s.board, CHANNELS, DIRECT);
}

profile_tests!(wrong_cubic_command);
fn wrong_cubic_command(id: &str) {
    let mut b = start(id);
    let mut s = session(&mut b, id);
    let frame = measurement(0x43, 0x80, 230);
    s.send(&frame);
    s.await_command(1);
    s.send(&particle_uart::reply(particle_uart::CALIBRATION[2], &[115]));
    s.await_command(1);
    s.answer(100);
    s.send(&frame);
    ask(s.board, "get_properties 3 4", "result 3 4 0 230");
    ask(s.board, "get_properties 91 13", SERIAL);
}

profile_tests!(bad_cubic_checksum);
fn bad_cubic_checksum(id: &str) {
    let mut b = start(id);
    let mut s = session(&mut b, id);
    let frame = measurement(0x43, 0x80, 230);
    s.send(&frame);
    s.await_command(1);
    s.send(&particle_uart::reply(
        particle_uart::VERSION[2],
        b"PM V3.01.1.01",
    ));
    s.await_command(2);
    s.send(&particle_uart::reply(
        particle_uart::SERIAL[2],
        particle_uart::SERIAL_DATA,
    ));
    s.await_command(3);
    let mut bad = particle_uart::reply(particle_uart::CALIBRATION[2], &[115]);
    bad[4] ^= 1;
    s.send(&bad);
    s.await_command(4);
    s.send(&frame);
    ask(s.board, "get_properties 3 4", "result 3 4 0 230");
    ask(s.board, "get_properties 91 13", SERIAL);
}

profile_tests!(cubic_calibration);
fn cubic_calibration(id: &str) {
    cubic(id, true);
}
profile_tests!(cubic_passive);
fn cubic_passive(id: &str) {
    cubic(id, false);
}

fn cubic(id: &str, active: bool) {
    let mut b = start(id);
    // The first 48 words hold the remapped exception vectors.
    let stack = particle_uart::Stack::mark(&mut b.mcu, STACK_BASE, 0x2000_2000);
    let peer = sensor_peer(&mut b, id);
    run(&mut b, 3600);
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    run(&mut b, 2000);
    assert!(b.fan.borrow().clock_hz() > 0);
    assert!(peer.sent().is_empty());
    peer.clear();
    let mut session = dialogue::Session {
        board: &mut b,
        peer,
        pulse_ms: None,
    };
    let cycles = session.board.mcu.stats;
    if active {
        session.calibration_and_replacement();
    } else {
        session.passive_and_silent();
    }
    assert_eq!(b.ee.borrow().data_writes, 0);
    let activity = if active { "calibration" } else { "passive" };
    particle_uart::report_cycles(id, activity, cycles, b.mcu.stats);
    stack.report(id, &b.mcu);
}

profile_tests!(zero_is_a_measurement);
fn zero_is_a_measurement(id: &str) {
    let mut b = start(id);
    let mut s = session(&mut b, id);
    let query = "get_properties 3 4 91 10 91 11 91 12 91 15";
    s.send(&measurement(0x42, 0x80, 0));
    ask(
        s.board,
        query,
        "result 3 4 0 0 91 10 0 0 91 11 0 0 91 12 0 0 91 15 -4004",
    );
    assert_eq!(super::panel::pm_digits(s.board), [0x3f; 3]);
    s.send(&measurement(0x44, 0x80, 0));
    ask(
        s.board,
        query,
        "result 3 4 0 0 91 10 0 0 91 11 0 0 91 12 -4004 91 15 0 1",
    );
    s.send(&measurement(0x43, 0x80, 0));
    ask(
        s.board,
        query,
        "result 3 4 0 0 91 10 -4004 91 11 -4004 91 12 -4004 91 15 -4004",
    );
}

profile_tests!(display_range);
fn display_range(id: &str) {
    let mut b = start(id);
    let mut s = session(&mut b, id);
    // The H44 measurement exceeds the three-digit panel. Preserve the
    // value in MIoT but saturate the panel instead of dropping a digit.
    s.send(&measurement(0x44, 0x80, 1045));
    ask(s.board, "get_properties 3 4", "result 3 4 0 1045");
    assert_eq!(super::panel::pm_digits(s.board), [0x6f; 3]);
    s.send(&measurement(0x44, 0x80, 3));
    ask(s.board, "get_properties 3 4", "result 3 4 0 3");
    assert_eq!(super::panel::pm_digits(s.board), [0x3f, 0x3f, 0x4f]);
}

profile_tests!(type_and_fan);
fn type_and_fan(id: &str) {
    let mut b = start(id);
    let mut s = session(&mut b, id);
    let query = "get_properties 91 14 91 12 91 15";
    let mut frame = measurement(0x42, 0x80, 20);
    frame[10..12].copy_from_slice(&620u16.to_be_bytes());
    checksum(&mut frame);
    s.send(&frame);
    ask(
        s.board,
        query,
        "result 91 14 0 \"H42\" 91 12 0 620 91 15 -4004",
    );
    s.send(&h44(0));
    ask(
        s.board,
        query,
        "result 91 14 0 \"H44\" 91 12 -4004 91 15 0 8",
    );
    // A nonzero word in the same position is not a fan reading on H43.
    frame[0] = 0x43;
    checksum(&mut frame);
    s.send(&frame);
    ask(
        s.board,
        query,
        "result 91 14 0 \"H43\" 91 12 -4004 91 15 -4004",
    );
}

profile_tests!(fault_notifications);
fn fault_notifications(id: &str) {
    let mut b = start(id);
    let mut s = session(&mut b, id);
    s.send(&h44(1));
    ask(s.board, "get_properties 91 3", "result 91 3 0 32");
    // Drain the first negotiated report before counting transitions.
    run(s.board, 800);
    let before = s.board.host.lines.len();
    run(s.board, 4800);
    ask(s.board, "get_properties 91 3", "result 91 3 0 36");
    s.send(&h44(0));
    run(s.board, 650);
    ask(s.board, "get_properties 91 3", "result 91 3 0 32");
    // The persistent NVM flag and changing PM fault are independent.
    // The simulated radio ACKs each report on its next polling step.
    let flags: Vec<_> = s.board.host.lines[before..]
        .iter()
        .filter_map(|(_, line)| {
            line.strip_prefix("properties_changed")?
                .split_once(" 91 3 ")?
                .1
                .split_whitespace()
                .next()
        })
        .collect();
    assert_eq!(flags, ["36", "32"], "particle fault transitions");
}
