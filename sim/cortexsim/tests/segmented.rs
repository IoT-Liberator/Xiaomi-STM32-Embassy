//! Exercise the actual ARMv6-M image. Expected levels come from independent
//! input sweeps. No original image or host-side device model is required.
//! Packaged transfers start directly at their reset vector. Only the defect
//! runner supplies an unsealed ELF from its isolated build tree.
//! The MIoT parser in mcu/crates/miot-session/src/numeric.rs rejects update_fw.
use cortexsim_core::mcu::Stop;
use cortexsim_purifier::product::{Product, ProductBoard, ProductOptions};

// 48 remapped vector words, 32 bytes of radio RX and one motor latch.
const STACK_BASE: u32 = 0x2000_00e4;

#[path = "segmented/air.rs"]
mod air;
#[path = "segmented/protection.rs"]
mod protection;
#[path = "segmented/storage.rs"]
mod storage;

// Keep each test selectable by board in the same way as the OLED suites.
macro_rules! profile_tests {
    ($scenario:ident) => {
        mod $scenario {
            #[test]
            fn mb4() {
                super::$scenario("mb4");
            }
            #[test]
            fn mb4a() {
                super::$scenario("mb4a");
            }
            #[test]
            fn rmb1() {
                super::$scenario("rmb1");
            }
        }
    };
}

#[test]
fn mb4() {
    exercise("mb4", 373);
}
#[test]
fn mb4a() {
    exercise("mb4a", 373);
}
#[test]
fn rmb1() {
    exercise("rmb1", 358);
}

fn start(id: &str) -> ProductBoard {
    let product = Product::by_id(id).unwrap();
    let options = ProductOptions {
        pms_control: true,
        ..Default::default()
    };
    let prefix = format!("PEMU_{}", id.to_ascii_uppercase());
    let board = if let Some(path) = std::env::var_os(format!("{prefix}_ELF")) {
        assert!(std::env::var_os("PEMU_DEFECT_TREE").is_some());
        ProductBoard::new(product, &std::fs::read(path).unwrap(), options)
    } else {
        let path = std::env::var_os(format!("{prefix}_PACK")).expect("candidate transfer");
        let transfer = std::fs::read(path).unwrap();
        let target: purifier_models::Target = id.parse().unwrap();
        assert_eq!(target.verify(&transfer).unwrap().len(), 56_316);
        ProductBoard::from_transfer(product, &transfer, options)
    }
    .expect("controller startup");
    board.mcu.sys.strict.on.set(true);
    board.pms.borrow_mut().pm25 = 74;
    board
}

fn run(b: &mut ProductBoard, ms: u64) {
    let end = b.run_ms(ms);
    assert_eq!(
        end,
        Stop::Reached,
        "pc={:x} strict={:?}",
        b.mcu.cpu.regs.r[15],
        b.mcu
            .sys
            .strict
            .errors
            .borrow()
            .first()
            .map(|e| (e.addr, e.write))
    );
    assert!(
        b.mcu.sys.strict.errors.borrow().is_empty(),
        "unexpected peripheral access"
    );
    assert!(b.reset_log.is_empty());
}

fn ask(b: &mut ProductBoard, cmd: &str, expected: &str) {
    assert_eq!(reply(b, cmd), expected);
}

fn reply(b: &mut ProductBoard, cmd: &str) -> String {
    // The simulator records protocol errors in lines, but only successes in results.
    let before = b.host.lines.len();
    b.host.queue.push_back(format!("down {cmd}"));
    for _ in 0..100 {
        run(b, 20);
        if let Some(answer) = firmware_scenarios::command_reply(&b.host.lines[before..]) {
            return answer.to_owned();
        }
    }
    panic!(
        "no reply to {cmd}, pc={:x}, lines={:?}",
        b.mcu.cpu.regs.r[15],
        b.host.lines.iter().rev().take(4).collect::<Vec<_>>()
    );
}

fn reject_updates(b: &mut ProductBoard, expected_hz: u32) {
    // The unqualified loader path must reject every request and keep polling.
    let flash = firmware_scenarios::FlashSnapshot::capture(&b.mcu);
    let starts = b.fan.borrow().run_episodes;
    for command in ["update_fw", "update_fw auto", "update_fw force"] {
        ask(b, command, "error \"command error\" -5001");
        assert_eq!(b.fan.borrow().clock_hz(), expected_hz);
        assert_eq!(b.fan.borrow().run_episodes, starts);
        flash.check(&b.mcu, &[]);
        assert_eq!(b.ee.borrow().data_writes, 0);
    }
}

/// An invalid frame must neither replace nor refresh the last good sample.
fn particle_loss_and_recovery(b: &mut ProductBoard, idle_hz: u32, active_hz: u32) {
    let before = {
        let mut sensor = b.pms.borrow_mut();
        sensor.corrupt_checksum = true;
        sensor.pm25 = 200;
        sensor.frames_sent
    };
    run(b, 2000);
    assert!(b.pms.borrow().frames_sent > before);
    assert_eq!(
        b.fan.borrow().clock_hz(),
        active_hz,
        "accepted a bad checksum"
    );
    // A replacement reading can reach GET before the next ramp step.
    // Only the injected value identifies this specific decoder defect.
    let reading = reply(b, "get_properties 3 4");
    assert_ne!(reading, "result 3 4 0 200", "accepted a bad checksum");
    assert_eq!(reading, "result 3 4 0 74");
    run(b, 3500);
    ask(b, "get_properties 3 4", "result 3 4 -4004");
    run(b, 37_000);
    assert_eq!(b.fan.borrow().clock_hz(), idle_hz);
    {
        let mut sensor = b.pms.borrow_mut();
        sensor.pm25 = 74;
        sensor.corrupt_checksum = false;
    }
    run(b, 2000);
    ask(b, "get_properties 3 4", "result 3 4 0 74");
    run(b, 20_000);
    assert_eq!(b.fan.borrow().clock_hz(), active_hz);
}

/// A release can acknowledge a fault only if the press began after it.
fn interrupted_power_press(id: &str, stall: bool) {
    let mut b = start(id);
    run(&mut b, 1500);
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    run(&mut b, 2000);
    assert!(b.fan.borrow().clock_hz() > 0);
    if stall {
        b.fan.borrow_mut().set_stalled(b.now_ps(), true);
        run(&mut b, 5500);
    }
    assert!(b.fan.borrow().clock_hz() > 0);
    b.set_key(0, true);
    run(&mut b, 50);
    if stall {
        run(&mut b, 1200);
    } else {
        b.set_guard(true);
        run(&mut b, 100);
        b.set_guard(false);
        run(&mut b, 50);
    }
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    let stops = b.fan.borrow().run_episodes;
    b.set_key(0, false);
    run(&mut b, 250);
    assert_eq!(
        b.fan.borrow().run_episodes,
        stops,
        "stale key release restarted drive"
    );
    ask(&mut b, "get_properties 2 1", "result 2 1 0 false");
    b.fan.borrow_mut().set_stalled(b.now_ps(), false);
    b.set_key(0, true);
    run(&mut b, 200);
    b.set_key(0, false);
    run(&mut b, 250);
    assert!(b.fan.borrow().clock_hz() > 0);
    assert_eq!(b.fan.borrow().run_episodes, stops + 1);
}

/// No network status, acknowledgments or settings arrive from the radio.
fn local_auto_without_radio_replies(id: &str, target_hz: u32) {
    let mut b = start(id);
    b.host.silent = true;
    run(&mut b, 8000);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    b.set_key(0, true);
    run(&mut b, 200);
    b.set_key(0, false);
    run(&mut b, 22_000);
    assert_eq!(b.fan.borrow().clock_hz(), target_hz);
    // Hold calibrated PM2.5 at 74 throughout, including H42 raw 115.
    // H44 raises the floor in either layout. A difference of 60 yields
    // index 39 even when the direct word is 8. Also send 39 directly.
    let floor = if id == "rmb1" { 384 } else { 401 };
    // The pinned peripheral stops after any Cubic request. This passive
    // replacement has no TX wire and keeps sending one frame per second.
    let peer = sensor_peer(&mut b, id);
    for (header, raw, direct, status, expected) in [
        (0x44, 74, 8, 1, floor),
        (0x43, 74, 8, 0, target_hz),
        (0x44, 74, 8, 1, floor),
        (0x42, 115, 8, 0, target_hz),
        (0x44, 74, 39, 0, floor),
        (0x42, 115, 8, 0, target_hz),
    ] {
        {
            let mut sensor = b.pms.borrow_mut();
            sensor.header = header;
            sensor.pm25 = raw;
            sensor.pm10 = 134;
            sensor.words[0] = direct;
            sensor.words[9] = status;
        }
        // The largest step is 28 Hz on 3C. Allow for a full frame
        // interval and the slower downward ramp of 369 Hz in 35.2 s.
        let frame = b.pms.borrow().frame();
        for _ in 0..9 {
            peer.send(b.now_ps(), &frame);
            run(&mut b, 1000);
        }
        assert_eq!(b.fan.borrow().clock_hz(), expected, "{id} H{header:02x}");
    }
    assert_eq!(peer.sent(), particle_uart::DIALOGUE.concat());
    assert_eq!(b.fan.borrow().run_episodes, 1);
    b.set_guard(true);
    run(&mut b, 125);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    assert!(b.host.sent.is_empty());
}

profile_tests!(h42_range_and_length_follow_the_wire_contract);
fn h42_range_and_length_follow_the_wire_contract(id: &str) {
    let mut b = start(id);
    let peer = sensor_peer(&mut b, id);
    run(&mut b, 3600);
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    run(&mut b, 2000);
    dialogue::Session {
        board: &mut b,
        peer,
        pulse_ms: None,
    }
    .h42_wire_range(1, 999);
}

profile_tests!(negotiated_particle_channels_follow_the_uart_sensor);
fn negotiated_particle_channels_follow_the_uart_sensor(id: &str) {
    let mut b = start(id);
    let stack = particle_uart::Stack::mark(&mut b.mcu, STACK_BASE, 0x2000_2000);
    let peer = sensor_peer(&mut b, id);
    run(&mut b, 3600);
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    run(&mut b, 2000);
    assert!(b.host.lines.iter().all(|(_, line)| !line.contains(" 91 ")));
    ask(&mut b, "get_properties 91 1", "result 91 1 0 1");
    for (header, expected) in [
        (0x42, "result 91 11 0 80 91 15 -4004"),
        (0x43, "result 91 11 -4004 91 15 -4004"),
        (0x44, "result 91 11 0 80 91 15 0 39"),
    ] {
        let frame = {
            let mut sensor = b.pms.borrow_mut();
            sensor.header = header;
            sensor.pm25 = 20;
            sensor.pm10 = 80;
            sensor.words[0] = 8;
            sensor.words[9] = u16::from(header == 0x44);
            sensor.frame()
        };
        peer.send(b.now_ps(), &frame);
        run(&mut b, 150);
        ask(&mut b, "get_properties 91 11 91 15", expected);
    }
    run(&mut b, 5000);
    ask(
        &mut b,
        "get_properties 91 11 91 15",
        "result 91 11 -4004 91 15 -4004",
    );
    stack.report(id, &b.mcu);
}

fn exercise(id: &str, target_hz: u32) {
    let model = format!("model {}", firmware_scenarios::segmented_model(id).unwrap());
    const STARTUP_MS: u64 = 3600;
    let mut b = start(id);
    run(&mut b, STARTUP_MS);
    assert!(
        b.host.lines.iter().any(|(_, line)| line == &model),
        "pc={:x}, lines={:?}",
        b.mcu.cpu.regs.r[15],
        b.host.lines
    );
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    assert_eq!(b.fan.borrow().run_episodes, 0);
    assert_eq!(b.host.lines[0].1 == "get_down", id == "rmb1");
    assert_eq!(
        b.host.lines.iter().any(|(_, line)| line == "mac"),
        id != "rmb1"
    );
    assert_eq!(
        b.host.lines.iter().any(|(_, line)| line == "country_code"),
        id != "mb4"
    );
    assert!(!b
        .host
        .lines
        .iter()
        .any(|(_, line)| line.starts_with("set_mcu_auto_ota")));
    reject_updates(&mut b, 0);
    ask(
        &mut b,
        "get_properties 4 1 4 3 4 4 9 1",
        if id == "rmb1" {
            "result 4 1 0 0 4 3 0 1000 4 4 0 0 9 1 0 0"
        } else {
            "result 4 1 0 100 4 3 0 0 4 4 -4005 9 1 0 0"
        },
    );
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    run(&mut b, 2000);
    ask(&mut b, "get_properties 3 4", "result 3 4 0 74");
    let idle_hz = if id == "rmb1" { 105 } else { 97 };
    assert!(
        b.fan.borrow().clock_hz() > idle_hz,
        "Auto waited for the minute mean"
    );
    run(&mut b, 20_000);
    let active_hz = b.fan.borrow().clock_hz();
    // At 74 the common curve is 19/45 of the way from the 55 to the
    // 100 µg/m³ anchor. The clock readout is in whole Hz.
    assert_eq!(active_hz, target_hz, "{id} settled Auto clock");
    assert_eq!(
        b.fan.borrow().run_episodes,
        1,
        "{id} restarted during the ramp"
    );
    reject_updates(&mut b, active_hz);
    particle_loss_and_recovery(&mut b, idle_hz, active_hz);
    let cortexsim_purifier::product::Display::Digits(panel) = &b.display else {
        panic!("expected a segment display")
    };
    {
        let panel = panel.borrow();
        assert!(panel.on && panel.data_bytes >= 14);
        assert_eq!((panel.unknown_commands, panel.ignored_bytes), (0, 0));
        let digits = if id == "rmb1" {
            [panel.ram[12] & 127, panel.ram[10] & 127, panel.ram[8] & 127]
        } else {
            [0, 1, 2].map(|index| {
                (0..7).fold(0, |mask, segment| {
                    mask | (((panel.ram[segment * 2] >> index) & 1) << segment)
                })
            })
        };
        assert_eq!(digits, [0x3f, 7, 0x66], "074 on the display");
    }
    if id == "rmb1" {
        assert!(b.sht4x.as_ref().unwrap().borrow().frames_read >= 2);
        ask(&mut b, "get_properties 3 1 3 7", "result 3 1 0 47 3 7 0 22");
        ask(&mut b, "set_properties 14 1 2", "result 14 1 0");
        run(&mut b, 150);
        let cortexsim_purifier::product::Display::Digits(panel) = &b.display else {
            unreachable!()
        };
        assert_eq!([6, 4].map(|i| panel.borrow().ram[i] & 127), [7, 6], "71 °F");
        ask(&mut b, "get_properties 3 7", "result 3 7 0 22");
        b.sht4x.as_ref().unwrap().borrow_mut().corrupt_crc = true;
        run(&mut b, 1200);
        ask(&mut b, "get_properties 3 1", "result 3 1 -4004");
        b.sht4x.as_ref().unwrap().borrow_mut().corrupt_crc = false;
        run(&mut b, 1200);
        ask(&mut b, "get_properties 3 1 3 7", "result 3 1 0 47 3 7 0 22");
    }
    b.set_key(usize::from(id != "mb4"), true);
    run(&mut b, 200);
    b.set_key(usize::from(id != "mb4"), false);
    run(&mut b, 50);
    let pitch = b.buzzer.borrow().freq_hz();
    assert!((pitch - 2445.0).abs() < 5.0, "key chirp {pitch} Hz");
    run(&mut b, 55);
    assert!(!b.buzzer.borrow().toggling());
    ask(&mut b, "get_properties 2 4", "result 2 4 0 1");
    assert_eq!(b.fan.borrow().clock_hz(), idle_hz);
    ask(&mut b, "set_properties 8 1 true", "result 8 1 0");
    b.set_guard(true);
    run(&mut b, 20);
    assert_eq!(b.fan.borrow().clock_hz(), 0, "contact did not stop drive");
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    let starts = b.fan.borrow().run_episodes;
    b.set_guard(false);
    run(&mut b, 250);
    ask(&mut b, "get_properties 2 1", "result 2 1 0 false");
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    assert_eq!(b.ee.borrow().data_writes, 0);
    assert_eq!(b.fan.borrow().run_episodes, starts);
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    run(&mut b, 200);
    assert_eq!(b.fan.borrow().run_episodes, starts + 1);
    assert_eq!(b.fan.borrow().clock_hz(), idle_hz);
    let feedback = b.fan.borrow().fg_pulses;
    run(&mut b, 1000);
    assert!(b.fan.borrow().fg_pulses > feedback);
    b.fan.borrow_mut().set_stalled(b.now_ps(), true);
    run(&mut b, 6500);
    assert_eq!(
        b.fan.borrow().clock_hz(),
        0,
        "lost feedback did not stop drive"
    );
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    ask(&mut b, "get_properties 2 1", "result 2 1 0 false");
    assert_eq!(b.fan.borrow().run_episodes, starts + 1);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    assert_eq!(b.ee.borrow().data_writes, 0);
    ask(&mut b, "get_properties 9 1", "result 9 1 0 0");
    if id == "rmb1" {
        assert!(b.host.events.is_empty());
        assert!(!b
            .host
            .lines
            .iter()
            .any(|(_, line)| line.starts_with("properties_changed")));
    }
    interrupted_power_press(id, false);
    interrupted_power_press(id, true);
    local_auto_without_radio_replies(id, target_hz);
    cubic(id);
}

#[path = "particles/dialogue.rs"]
mod dialogue;
#[path = "harness/particle_uart.rs"]
mod particle_uart;

impl dialogue::Appliance for ProductBoard {
    fn advance(&mut self, ms: u64) {
        run(self, ms)
    }
    fn now_ps(&mut self) -> u64 {
        ProductBoard::now_ps(self)
    }
    fn pm(&mut self) -> String {
        let result = reply(self, "get_properties 3 4");
        let value = result
            .strip_prefix("result 3 4 ")
            .expect("wrong PM property");
        value.strip_prefix("0 ").unwrap_or(value).into()
    }
    fn running(&mut self) -> bool {
        self.fan.borrow().clock_hz() > 0
    }
    fn trip(&mut self) {
        self.set_guard(true);
        for latency in 1..=20 {
            run(self, 1);
            if self.fan.borrow().clock_hz() == 0 {
                eprintln!(
                    "Particle UART interlock: {} stop within {latency} ms",
                    self.product.id
                );
                break;
            }
        }
    }
}

fn sensor_peer(b: &mut ProductBoard, id: &str) -> particle_uart::Peer {
    // The simulator has no PMS control pin on 4 Lite. Also observe the
    // unassigned outputs directly, including the possible shared supply.
    let unassigned: &[(u8, u8)] = if id == "rmb1" {
        &[(0, 1), (0, 5), (0, 7), (1, 0)]
    } else {
        &[]
    };
    particle_uart::Peer::replace(&mut b.devices, &b.pms, unassigned)
}

fn cubic(id: &str) {
    for active in [true, false] {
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
}
