//! Exercise the MCU with the radio's reserved queue and one external
//! source. Keep a second UART peer active for the Cubic serial exchange.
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
    let icr = if id == "rmb1" {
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
        "result 91 3 0 0 91 13 0 \"00000001000200030004\"",
    );
    ask(sensor.board, "get_properties 91 1", "result 91 1 0 1");
    ask(
        sensor.board,
        "get_properties 91 2 91 60",
        "result 91 2 0 272 91 60 0 2",
    );
    ask(
        sensor.board,
        "get_properties 91 50",
        "result 91 50 0 \"010118303c3f01\"",
    );
    let open = r#"air_set 91 53 "010000000100000000""#;
    ask(
        sensor.board,
        r#"set_properties 91 53 "010000000100000000""#,
        "result 91 53 -4004",
    );
    ask(sensor.board, open, "result 91 53 0");
    ask(
        sensor.board,
        r#"air_set 91 51 "0100000002000000020005342050726f""#,
        "result 91 51 0",
    );
    // Remote PM2.5 = 20, PM10 = 80, 30 seconds remaining. Coarse 39
    // determines the request independently of local PM2.5 = 12.
    let sample = r#"air_set 91 52 "010000000300000002000100000000003075000005000014005000""#;
    ask(sensor.board, sample, "result 91 52 0");
    ask(sensor.board, sample, "result 91 52 0");
    sensor.send(&frame);
    ask(
        sensor.board,
        r#"air_set 91 57 "010000000400000001""#,
        "result 91 57 0",
    );
    ask(
        sensor.board,
        "air_get 91 55",
        r#"result 91 55 0 "01000000040000000001020014000000""#,
    );
    ask(
        sensor.board,
        r#"air_set 91 53 "0100000005000000030106""#,
        "result 91 53 0",
    );
    ask(
        sensor.board,
        "air_get 91 55",
        r#"result 91 55 0 "01000000050000000601020027000000""#,
    );
    let rpm = if id == "rmb1" { 1536u16 } else { 1607 };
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
        "result 91 3 0 4 91 13 0 \"00000001000200030004\"",
    );
    ask(sensor.board, "get_properties 91 1", "result 91 1 0 1");
    ask(sensor.board, open, "result 91 53 -4006");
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
