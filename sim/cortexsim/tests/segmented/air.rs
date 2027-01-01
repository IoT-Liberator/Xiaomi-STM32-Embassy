//! Exercise the MCU with the radio's reserved queue and three external
//! sources. Keep a second UART peer active for the Cubic serial exchange.
use super::{ask, dialogue, particle_uart, reply, run, sensor_peer, start, ProductBoard};

#[test]
fn mb4() {
    exercise("mb4");
}

#[test]
fn mb4a() {
    exercise("mb4a");
}

#[test]
fn rmb1() {
    exercise("rmb1");
}

fn running_image(b: &mut ProductBoard, id: &str) {
    // The defect runner supplies only a mutated ELF, with no sealed padding.
    if std::env::var_os("PEMU_DEFECT_TREE").is_some() {
        return;
    }
    let file = std::env::var_os(format!("PEMU_{}_PACK", id.to_ascii_uppercase())).unwrap();
    let transfer = std::fs::read(file).unwrap();
    let program = &transfer[..transfer.len() - 6];
    let crc = firmware_scenarios::crc32(program);
    ask(
        b,
        "get_properties 91 4",
        &format!("result 91 4 0 \"{},{crc:08x}\"", program.len()),
    );
    let answer = reply(b, "get_properties 91 5");
    let (version, build) = answer
        .strip_prefix("result 91 5 0 \"")
        .unwrap()
        .strip_suffix('"')
        .unwrap()
        .split_once('+')
        .unwrap();
    if let Ok(expected) = std::env::var("SIM_VERSION") {
        assert_eq!(version, expected);
    }
    if let Ok(expected) = std::env::var("SIM_BUILD") {
        assert_eq!(
            build,
            if expected.is_empty() {
                "00000000"
            } else {
                &expected
            }
        );
    }
    assert_eq!(build.len(), 8);
    assert!(build
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')));
}

fn exercise(id: &str) {
    let mut b = start(id);
    let stack = particle_uart::Stack::mark(&mut b.mcu, super::STACK_BASE, 0x2000_2000);
    let icr = if super::indexed(id) {
        0x4000_4420
    } else {
        0x4001_3820
    };
    b.mcu.sys.watch_writes(Some((icr, icr + 4)));
    let peer = sensor_peer(&mut b, id);
    run(&mut b, 3600);
    running_image(&mut b, id);
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    let mut sensor = dialogue::Session {
        board: &mut b,
        peer,
        pulse_ms: None,
    };
    let frame = particle_uart::measurement(0x43, 0x80, 12);
    sensor.send(&frame);
    sensor.answer(100);
    sensor.send(&frame);
    ask(
        sensor.board,
        "get_properties 91 3 91 13",
        "result 91 3 0 32 91 13 0 \"00000001000200030004\"",
    );
    ask(sensor.board, "get_properties 91 1", "result 91 1 0 1");
    ask(
        sensor.board,
        "get_properties 91 2 91 60",
        "result 91 2 0 3922 91 60 0 2",
    );
    ask(
        sensor.board,
        "get_properties 91 50",
        "result 91 50 0 \"010318303c3f01\"",
    );
    ask(
        sensor.board,
        r#"set_properties 91 53 "010000000100000000""#,
        "result 91 53 -4004",
    );
    ask(sensor.board, OPEN, "result 91 53 0");
    ask(sensor.board, REGISTER, "result 91 51 0");
    // Remote PM2.5 = 20, PM10 = 80, 30 seconds remaining. Coarse 39
    // determines the request independently of local PM2.5 = 12.
    ask(sensor.board, PAIR, "result 91 52 0");
    ask(sensor.board, PAIR, "result 91 52 0");
    sensor.send(&frame);
    ask(sensor.board, ENABLE, "result 91 57 0");
    ask(
        sensor.board,
        "air_get 91 55",
        r#"result 91 55 0 "01000000040000000001020014000000""#,
    );
    ask(sensor.board, SELECT_COARSE, "result 91 53 0");
    ask(sensor.board, "air_get 91 55", REMOTE_COARSE);
    let rpm = if super::indexed(id) { 1536u16 } else { 1607 };
    let [low, high] = rpm.to_le_bytes();
    ask(
        sensor.board,
        "air_get 91 56",
        &format!("result 91 56 0 \"010000000500000001020006{low:02x}{high:02x}\""),
    );
    ask(
        sensor.board,
        "get_properties 3 4 91 15",
        "result 3 4 0 12 91 15 -4004",
    );
    ask(
        sensor.board,
        r#"air_set 91 59 "010000000600000001""#,
        "result 91 59 -4004",
    );
    sensor.board.host.silent = true;
    run(sensor.board, 6000);
    sensor.board.host.silent = false;
    ask(sensor.board, "air_get 91 55", "result 91 55 -4004");
    ask(
        sensor.board,
        "get_properties 91 3 91 13",
        "result 91 3 0 36 91 13 0 \"00000001000200030004\"",
    );
    ask(sensor.board, "get_properties 91 1", "result 91 1 0 1");
    ask(sensor.board, OPEN, "result 91 53 -4006");
    ask(
        sensor.board,
        r#"air_set 91 53 "020000000100000000""#,
        "result 91 53 0",
    );
    sensor.send(&frame);
    ask(
        sensor.board,
        "air_get 91 55",
        r#"result 91 55 0 "0200000001000000000100000c000000""#,
    );
    sensor.board.set_guard(true);
    run(sensor.board, 20);
    assert_eq!(sensor.board.fan.borrow().clock_hz(), 0);
    assert!(
        sensor
            .board
            .mcu
            .sys
            .take_watched_writes()
            .iter()
            .all(|(_, _, flags)| flags & 15 == 0),
        "radio UART error while running Auto"
    );
    stack.report(id, &sensor.board.mcu);
}

mod dma_overrun {
    use super::*;
    use cortexsim_core::cpu::Memory;

    #[test]
    fn mb4() {
        lost_prefix("mb4", 8);
    }
    #[test]
    fn mb4a() {
        lost_prefix("mb4a", 8);
    }
    #[test]
    fn rmb1() {
        lost_prefix("rmb1", 16);
    }

    // Two full turns of the RX buffer can leave the producer cursor exactly
    // where it started. The untrusted suffix alone looks like a power SET.
    fn lost_prefix(id: &str, shift: u32) {
        let mut b = start(id);
        run(&mut b, 3600);
        let wire = format!("{}down set_properties 2 1 true", "x".repeat(64));
        b.host.queue.push_back(wire.clone());
        for _ in 0..100 {
            run(&mut b, 20);
            if b.host.sent.last().is_some_and(|(_, sent)| sent == &wire) {
                break;
            }
        }
        let (at, sent) = b.host.sent.last().unwrap();
        assert_eq!(sent, &wire);
        let end = at * 1_000_000 + 5_600_000;
        // Hold only the CPU in the simulator's idle loop. The USART and
        // DMA continue at 115200 baud. 64 bytes arrive before the first
        // 'd' completes. The 20 ms safety deadline remains armed.
        let saved = b.mcu.cpu.regs;
        assert_eq!(b.mcu.cpu.it_n, 0);
        b.mcu.cpu.regs.r[15] = 0x0800_0101;
        assert_eq!(b.run_until_ns(end), cortexsim_core::mcu::Stop::Reached);
        b.mcu.cpu.regs = saved;
        assert_eq!((b.mcu.mem.read32(0x4002_0000) >> shift) & 6, 6);
        run(&mut b, 50);
        assert_eq!(b.fan.borrow().run_episodes, 0);
        ask(&mut b, "get_properties 2 1", "result 2 1 0 false");
        assert_eq!(b.fan.borrow().run_episodes, 0);
        ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
        run(&mut b, 200);
        assert!(b.fan.borrow().clock_hz() > 0);
    }
}

// Radio vectors are independent of the production encoder. Source 2
// advertises PM2.5 and PM10. Transaction 3 is the first observation.
const OPEN: &str = r#"air_set 91 53 "010000000100000000""#;
const REGISTER: &str = r#"air_set 91 51 "0100000002000000020005342050726f""#;
const PAIR: &str = r#"air_set 91 52 "010000000300000002000100000000003075000005000014005000""#;
const ENABLE: &str = r#"air_set 91 57 "010000000400000001""#;
const SELECT_COARSE: &str = r#"air_set 91 53 "0100000005000000030106""#;
const REMOTE_COARSE: &str = r#"result 91 55 0 "01000000050000000601020027000000""#;
const EFFECTIVE: &str = "air_get 91 55";

// H42 raw 115 maps to local PM2.5 = 74, without a local coarse index.
// That exceeds the remote PM2.5 = 20 but not its PM10 = 80.
fn registered(id: &str) -> ProductBoard {
    let mut b = start(id);
    {
        let mut p = b.pms.borrow_mut();
        p.header = 0x42;
        p.pm25 = 115;
    }
    run(&mut b, 3000);
    ask(&mut b, "get_properties 91 1", "result 91 1 0 1");
    ask(
        &mut b,
        "get_properties 91 50",
        r#"result 91 50 0 "010318303c3f01""#,
    );
    ask(&mut b, OPEN, "result 91 53 0");
    ask(&mut b, REGISTER, "result 91 51 0");
    b
}

fn enabled(id: &str, sample: &str) -> ProductBoard {
    let mut b = registered(id);
    ask(&mut b, sample, "result 91 52 0");
    ask(&mut b, ENABLE, "result 91 57 0");
    b
}

profile_tests!(coarse);
fn coarse(id: &str) {
    let mut b = enabled(id, PAIR);
    super::power_on(&mut b);
    ask(
        &mut b,
        "get_properties 3 4 91 15",
        "result 3 4 0 74 91 15 -4004",
    );
    ask(
        &mut b,
        EFFECTIVE,
        r#"result 91 55 0 "0100000004000000000100004a000000""#,
    );
    ask(&mut b, SELECT_COARSE, "result 91 53 0");
    // 39 from (80-20)*13/20, never 3 from (80-74)*13/20.
    assert_eq!(
        reply(&mut b, EFFECTIVE),
        REMOTE_COARSE,
        "wrong coarse source"
    );
    let rpm = if super::indexed(id) { 1536u16 } else { 1607 };
    let [lo, hi] = rpm.to_le_bytes();
    ask(
        &mut b,
        "air_get 91 56",
        &format!("result 91 56 0 \"010000000500000001020006{lo:02x}{hi:02x}\""),
    );
}

profile_tests!(expiry);
fn expiry(id: &str) {
    // Replaying the same transaction must not prolong its 2 s deadline.
    let sample = r#"air_set 91 52 "01000000030000000200010000000000d007000005000014005000""#;
    let mut b = registered(id);
    ask(&mut b, sample, "result 91 52 0");
    let at = b.now_ms();
    run(&mut b, 850);
    ask(&mut b, sample, "result 91 52 0");
    ask(&mut b, ENABLE, "result 91 57 0");
    ask(&mut b, SELECT_COARSE, "result 91 53 0");
    ask(&mut b, EFFECTIVE, REMOTE_COARSE);
    let elapsed = b.now_ms() - at;
    assert!(elapsed < 2000);
    run(&mut b, 2010 - elapsed);
    assert_eq!(
        reply(&mut b, EFFECTIVE),
        r#"result 91 55 0 "01000000050000000600000000000000""#,
        "expired source retained"
    );
    assert!(b.now_ms() - at < 2850);
}

// All transactions in these vectors use session 1. Keep the payload
// visible and independent from the production decoder.
fn put(b: &mut ProductBoard, property: u8, transaction: u8, payload: &str) {
    let cmd = format!(r#"air_set 91 {property} "01000000{transaction:02x}000000{payload}""#);
    ask(b, &cmd, &format!("result 91 {property} 0"));
}

profile_tests!(capacity);
fn capacity(id: &str) {
    let mut b = enabled(id, PAIR);
    super::power_on(&mut b);
    ask(&mut b, SELECT_COARSE, "result 91 53 0");
    ask(&mut b, EFFECTIVE, REMOTE_COARSE);
    // Source 1 reports PM2.5 = 120 without PM10. Source 3 reports
    // PM2.5 = 100 and PM10 = 140. Source 2 still wins coarse (39).
    put(&mut b, 51, 6, "010031414c505354554741");
    put(&mut b, 52, 7, "0100010000000000307500000100007800");
    put(&mut b, 51, 8, "030005");
    put(&mut b, 52, 9, "03000100000000003075000005000064008c00");
    ask(
        &mut b,
        r#"air_set 91 51 "010000000a00000004000148414c4c""#,
        "result 91 51 -4004",
    );
    ask(
        &mut b,
        EFFECTIVE,
        r#"result 91 55 0 "01000000090000000601020027000000""#,
    );
    put(&mut b, 53, 10, "030100");
    ask(
        &mut b,
        EFFECTIVE,
        r#"result 91 55 0 "010000000a0000000001010078000000""#,
    );
    ask(&mut b, "get_properties 3 4", "result 3 4 0 74");
    assert_eq!(super::panel::pm_digits(&b), [0x3f, 7, 0x66]);
    // Withdraw source 2 and reuse its slot. The new occupant must not
    // inherit the name, readings or pair history. Source 3 now wins (26).
    put(&mut b, 53, 11, "010200");
    put(&mut b, 51, 12, "04000148414c4c");
    put(&mut b, 53, 13, "030106");
    ask(
        &mut b,
        EFFECTIVE,
        r#"result 91 55 0 "010000000d000000060103001a000000""#,
    );
    ask(
        &mut b,
        "air_get 91 54",
        r#"result 91 54 0 "010000000d000000010604000100000000000000000000000000000048414c4c""#,
    );
    put(&mut b, 53, 14, "010300");
    ask(
        &mut b,
        EFFECTIVE,
        r#"result 91 55 0 "010000000e0000000600000000000000""#,
    );
}

profile_tests!(sequence);
fn sequence(id: &str) {
    let mut b = enabled(id, PAIR);
    ask(&mut b, SELECT_COARSE, "result 91 53 0");
    // A different transaction with the same observation sequence is stale.
    ask(
        &mut b,
        r#"air_set 91 52 "010000000600000002000100000000003075000005000044004400""#,
        "result 91 52 -4006",
    );
    ask(&mut b, EFFECTIVE, REMOTE_COARSE);
    // Null on just PM10 withdraws the derived channel immediately.
    ask(
        &mut b,
        r#"air_set 91 52 "0100000006000000020002000000000030750000000400""#,
        "result 91 52 0",
    );
    ask(
        &mut b,
        EFFECTIVE,
        r#"result 91 55 0 "01000000060000000600000000000000""#,
    );
    ask(
        &mut b,
        r#"air_set 91 52 "01000000070000000200030000000000307500000400005000""#,
        "result 91 52 0",
    );
    ask(
        &mut b,
        EFFECTIVE,
        r#"result 91 55 0 "01000000070000000601020027000000""#,
    );
}

profile_tests!(private_transport);
fn private_transport(id: &str) {
    let mut b = super::boot(id);
    ask(&mut b, OPEN, "result 91 53 -4004");
    ask(&mut b, "get_properties 91 1", "result 91 1 0 1");
    ask(&mut b, REGISTER, "result 91 51 -4004");
    ask(&mut b, OPEN, "result 91 53 0");
    ask(&mut b, REGISTER, "result 91 51 0");
    ask(
        &mut b,
        &PAIR.replace("air_set", "set_properties"),
        "result 91 52 -4004",
    );
    ask(&mut b, r#"air_set 91 52 "xyz""#, "result 91 52 -4005");
    ask(
        &mut b,
        r#"air_set 91 52 "00" 2 1 true"#,
        "result 91 52 -4005",
    );
    ask(&mut b, PAIR, "result 91 52 0");
    ask(&mut b, ENABLE, "result 91 57 0");
    ask(&mut b, "get_properties 91 55", "result 91 55 -4004");
    ask(
        &mut b,
        r#"air_set 91 59 "010000000500000001""#,
        "result 91 59 -4004",
    );
    ask(&mut b, "get_properties 2 1", "result 2 1 0 false");
    assert_eq!(b.fan.borrow().run_episodes, 0);
    assert_eq!(b.ee.borrow().data_writes, 0);
}

profile_tests!(capacity_under_load);
fn capacity_under_load(id: &str) {
    // All six channels, a 24-byte name, a text curve write and a full
    // numeric batch share the same 8 KiB SRAM. Check the reserved low
    // memory after use and stop the drive while the UART is busy.
    use cortexsim_core::cpu::Memory;
    let mut b = start(id);
    let stack = particle_uart::Stack::mark(&mut b.mcu, super::STACK_BASE, 0x2000_2000);
    run(&mut b, 3000);
    let latch = b.mcu.mem.read32(super::STACK_BASE - 4);
    ask(&mut b, "get_properties 91 1", "result 91 1 0 1");
    ask(&mut b, OPEN, "result 91 53 0");
    let name = "41".repeat(24);
    // Each slot has a 24-byte name and all six values. The last slot
    // contributes PM2.5 = 150, PM1 = 4, PM10 = 180, TVOC = 100 ppb,
    // 22°C and 48% RH. The first two slots have lower fine readings.
    for source in 1..=3u8 {
        put(&mut b, 51, source * 2, &format!("{source:02x}003f{name}"));
        let fine = source * 50;
        let sample =
            format!("{source:02x}00010000000000307500003f0000{fine:02x}000400b4006400dc00e001");
        put(&mut b, 52, source * 2 + 1, &sample);
    }
    put(&mut b, 57, 8, "01");
    super::power_on(&mut b);
    ask(
        &mut b,
        EFFECTIVE,
        r#"result 91 55 0 "01000000080000000001030096000000""#,
    );
    ask(&mut b, super::curve::AUTO, "result 91 31 0");
    ask(
        &mut b,
        r#"air_set 91 53 "0100000009000000030305""#,
        "result 91 53 0",
    );
    let page = reply(&mut b, "air_get 91 54");
    assert!(
        page.starts_with(r#"result 91 54 0 "0100000009000000030503003f010100e0010000"#),
        "{page}"
    );
    assert!(
        page.ends_with(&format!("{name}\"")),
        "truncated source name"
    );
    ask(
        &mut b,
        "range_get 91 62 91 21 1",
        r#"result 91 62 0 "1,91,21,1,0,600,1,0""#,
    );
    let full = format!("down set_properties{}", " 6 1 false".repeat(32));
    let before = b.host.lines.len();
    b.host.queue.push_back(full.clone());
    for _ in 0..50 {
        run(&mut b, 20);
        if b.host.sent.last().is_some_and(|(_, sent)| sent == &full) {
            break;
        }
    }
    assert_eq!(b.host.sent.last().unwrap().1, full);
    assert!(b.fan.borrow().clock_hz() > 0);
    b.set_guard(true);
    run(&mut b, 20);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    run(&mut b, 200);
    let expected = format!("result{}", " 6 1 0".repeat(32));
    assert_eq!(
        firmware_scenarios::command_reply(&b.host.lines[before..]),
        Some(expected.as_str())
    );
    assert_eq!(
        b.mcu.mem.read32(super::STACK_BASE - 4),
        latch,
        "motor latch overwritten"
    );
    for i in 0..48 {
        let at = i * 4;
        assert_eq!(
            b.mcu.mem.read32(0x2000_0000 + at),
            b.mcu.mem.read32(0x0800_2000 + at),
            "SRAM vector {i} overwritten"
        );
    }
    stack.report(id, &b.mcu);
}
