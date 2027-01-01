//! Exercise the actual ARMv6-M image. Expected levels come from independent
//! input sweeps. No original image or host-side device model is required.
//! Packaged transfers start directly at their reset vector. Only the defect
//! runner supplies an unsealed ELF from its isolated build tree.
//! The MIoT parser in mcu/crates/miot-session/src/numeric.rs rejects update_fw.
use cortexsim_core::{cpu::Memory, mcu::Stop};
use firmware_scenarios::assembly::{Product, ProductBoard, ProductOptions};

// 48 remapped vector words, 32 bytes of radio RX and one motor latch.
const STACK_BASE: u32 = 0x2000_00e4;

// Each scenario runs against all three transfers unless the physical
// control, bus or protocol under test only exists on some of them.
macro_rules! profile_tests {
    ($scenario:ident) => {
        profile_tests!($scenario, mb4, mb4a, rmb1);
    };
    ($scenario:ident, $($board:ident),+) => {
        mod $scenario {
            $(#[test]
            fn $board() {
                super::$scenario(stringify!($board));
            })+
        }
    };
}

fn i2c_pad_registers(id: &str) {
    let board = boot(id);
    // Independent pin expectations. Read physical registers even though the
    // emulated addressed devices use the controller-side bus model.
    let pads: &[(u32, u32, Option<u32>)] = if id == "rmb1" {
        &[
            (0x4800_0400, 8, Some(1)),
            (0x4800_0400, 9, Some(1)),
            (0x4800_1400, 6, None),
            (0x4800_1400, 7, None),
        ]
    } else {
        &[(0x4800_0400, 10, Some(1)), (0x4800_0400, 11, Some(1))]
    };
    for &(port, pin, alternate) in pads {
        let field = |register, bit, mask| (board.mcu.mem.read32(register) >> bit) & mask;
        assert_eq!(field(port, 2 * pin, 3), 2, "{id} AF mode");
        assert_eq!(field(port + 4, pin, 1), 1, "{id} open drain");
        assert_eq!(field(port + 0x0c, 2 * pin, 3), 1, "{id} internal pull-up");
        if let Some(af) = alternate {
            assert_eq!(field(port + 0x20 + (pin / 8) * 4, (pin % 8) * 4, 15), af);
        }
    }
}
profile_tests!(i2c_pad_registers);

#[path = "harness/lockstep.rs"]
mod lockstep;
fn radio_lockstep(id: &str) {
    lockstep::exercise(
        id,
        firmware_scenarios::segmented_model(id).unwrap(),
        start(id).elf,
        (2, 1),
        (3, 4),
    );
}
profile_tests!(radio_lockstep);

#[path = "segmented/air.rs"]
mod air;
#[path = "harness/auto_policy.rs"]
mod auto_policy;
#[path = "segmented/climate.rs"]
mod climate;
#[path = "segmented/curve.rs"]
mod curve;
#[path = "segmented/motor.rs"]
mod motor;
#[path = "segmented/operation.rs"]
mod operation;
#[path = "segmented/panel.rs"]
mod panel;
#[path = "segmented/particles.rs"]
mod particles;
#[path = "segmented/protection.rs"]
mod protection;
#[path = "segmented/radio.rs"]
mod radio;
#[path = "segmented/storage.rs"]
mod storage;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Keys {
    Combined,
    ModeWithLock,
    ModeWithWake,
}

// Independent wire and hardware observations. A key layout never
// determines the protocol version, the property map or a motor speed.
#[derive(Clone, Copy)]
struct Reference {
    keys: Keys,
    indexed: bool,
    version: &'static str,
    ble: &'static str,
    announcement_ms: u64,
    country_query: bool,
    sleep_hz: u32,
    // Nominal targets at 0, 20, 35, 55, 100 and 150 µg/m³ (docs/apps/purifier/auto-curve.md).
    auto_rpm: [i32; 6],
    settled_hz: u32,
}

fn reference(id: &str) -> Reference {
    const DIRECT: Reference = Reference {
        keys: Keys::Combined,
        indexed: false,
        version: "0006",
        ble: "2819 1234",
        announcement_ms: 2270,
        country_query: false,
        sleep_hz: 97,
        auto_rpm: [388, 952, 1279, 1410, 1607, 2000],
        settled_hz: 373,
    };
    match id {
        "mb4" => DIRECT,
        "mb4a" => Reference {
            keys: Keys::ModeWithLock,
            version: "0012",
            ble: "4692 1234",
            announcement_ms: 2290,
            country_query: true,
            ..DIRECT
        },
        "rmb1" => Reference {
            keys: Keys::ModeWithWake,
            indexed: true,
            version: "0058",
            ble: "5251 0058",
            announcement_ms: 2290,
            country_query: true,
            sleep_hz: 105,
            auto_rpm: [420, 936, 1236, 1356, 1536, 1896],
            settled_hz: 358,
        },
        _ => panic!("missing board fixture for {id}"),
    }
}

fn keys(id: &str) -> Keys {
    reference(id).keys
}
fn indexed(id: &str) -> bool {
    reference(id).indexed
}
fn sleep_hz(id: &str) -> u32 {
    reference(id).sleep_hz
}
fn settled_hz(id: &str) -> u32 {
    reference(id).settled_hz
}

fn boot(id: &str) -> ProductBoard {
    let mut b = start(id);
    run(&mut b, 3000);
    b
}

fn power_on(b: &mut ProductBoard) {
    ask(b, "set_properties 2 1 true", "result 2 1 0");
    run(b, 100);
    assert!(b.fan.borrow().clock_hz() > 0);
}

fn press(b: &mut ProductBoard, key: usize, duration: u64) {
    b.set_key(key, true);
    run(b, duration);
    b.set_key(key, false);
    run(b, 100);
}

#[test]
fn mb4() {
    operation::exercise("mb4");
}
#[test]
fn mb4a() {
    operation::exercise("mb4a");
}
#[test]
fn rmb1() {
    operation::exercise("rmb1");
}

/// A direct test invocation must make the same unambiguous choice as xtask.
enum FirmwareInput {
    Transfer(std::ffi::OsString),
    Mutation(std::ffi::OsString),
}

fn firmware_input(id: &str) -> FirmwareInput {
    let prefix = format!("PEMU_{}", id.to_ascii_uppercase());
    match (
        std::env::var_os(format!("{prefix}_PACK")),
        std::env::var_os(format!("{prefix}_ELF")),
        std::env::var_os("PEMU_DEFECT_TREE"),
    ) {
        (Some(path), None, None) => FirmwareInput::Transfer(path),
        (None, Some(path), Some(marker)) if marker == "1" => FirmwareInput::Mutation(path),
        _ => panic!("{id} needs either a native transfer alone or a marked defect ELF"),
    }
}

fn start(id: &str) -> ProductBoard {
    let product = Product::by_id(id).unwrap();
    let options = ProductOptions {
        pms_control: true,
        ..firmware_scenarios::assembly::reference_stimuli(product)
    };
    let board = match firmware_input(id) {
        FirmwareInput::Mutation(path) => {
            ProductBoard::new(product, &std::fs::read(path).unwrap(), options)
        }
        FirmwareInput::Transfer(path) => {
            let transfer = std::fs::read(path).unwrap();
            let target: purifier_profiles::Target = id.parse().unwrap();
            assert_eq!(target.verify(&transfer).unwrap().len(), 56_316);
            ProductBoard::from_transfer(product, &transfer, options)
        }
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

profile_tests!(interrupted_by_stall);
fn interrupted_by_stall(id: &str) {
    interrupted_power_press(id, true);
}
profile_tests!(interrupted_by_contact);
fn interrupted_by_contact(id: &str) {
    interrupted_power_press(id, false);
}

// No network status, acknowledgments or settings arrive from the radio.
profile_tests!(local_auto_without_radio_replies);
fn local_auto_without_radio_replies(id: &str) {
    let target_hz = settled_hz(id);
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
    let floor = if indexed(id) { 384 } else { 401 };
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
    let unassigned: &[(u8, u8)] = if indexed(id) {
        &[(0, 1), (0, 5), (0, 7), (1, 0)]
    } else {
        &[]
    };
    particle_uart::Peer::replace(b, unassigned)
}

#[path = "harness/delayed_radio.rs"]
mod delayed_radio;

profile_tests!(cold_boot_repeats_uart_and_pin_trace);
fn cold_boot_repeats_uart_and_pin_trace(id: &str) {
    let prefix = format!("PEMU_{}", id.to_ascii_uppercase());
    assert!(std::env::var_os(format!("{prefix}_ELF")).is_none());
    let boot = || {
        let board = boot(id);
        let identity = firmware_scenarios::segmented_model(id).unwrap();
        assert_eq!(
            board.host.first("model ").unwrap().1,
            format!("model {identity}")
        );
        assert!(board.host.polls > 0);
        assert!(board.trace.events > 0);
        (board.trace, board.host.lines)
    };
    assert_eq!(boot(), boot(), "fresh candidate boots diverged");
}

profile_tests!(physical_taps_are_applied_once_during_a_delayed_radio_reply);
fn physical_taps_are_applied_once_during_a_delayed_radio_reply(id: &str) {
    let mut board = boot(id);
    power_on(&mut board);
    let key = usize::from(keys(id) != Keys::Combined);
    ask(&mut board, "get_properties 2 4", "result 2 4 0 0");
    ask(&mut board, "get_properties 91 1", "result 91 1 0 1");
    let generation = |board: &mut ProductBoard| {
        let line = reply(board, "get_properties 91 30");
        delayed_radio::generation(line.strip_prefix("result 91 30 0 ").unwrap())
    };
    let mut revision = generation(&mut board);
    let request =
        "down get_properties 2 1 2 4 91 1 91 2 91 3 91 4 91 5 91 10 91 11 91 12 91 13 91 14 91 15";
    for (offset, mode) in [(0, 1), (17, 2)] {
        let reply = delayed_radio::SlowReply::start(&mut board, request, true);
        run(&mut board, offset);
        board.set_key(key, true);
        run(&mut board, 100);
        reply.assert_pending(&board);
        board.set_key(key, false);
        run(&mut board, 100);
        reply.restore(&mut board);
        run(&mut board, 1800);
        let expected = format!("result 2 4 0 {mode}");
        ask(&mut board, "get_properties 2 4", &expected);
        run(&mut board, 300);
        ask(&mut board, "get_properties 2 4", &expected);
        let next = generation(&mut board);
        assert_eq!(
            next,
            revision.wrapping_add(1),
            "press applied more or less than once"
        );
        revision = next;
    }
    assert_eq!(board.fan.borrow().run_episodes, 1);
    let reply = delayed_radio::SlowReply::start(&mut board, request, true);
    assert!(board.fan.borrow().clock_hz() > 0);
    board.set_guard(true);
    run(&mut board, 20);
    assert_eq!(
        board.fan.borrow().clock_hz(),
        0,
        "contact did not stop the motor within 20 ms"
    );
    reply.assert_pending(&board);
    reply.restore(&mut board);
    run(&mut board, 300);
    assert_eq!(
        board.fan.borrow().clock_hz(),
        0,
        "contact stop was lost after the reply"
    );
}

profile_tests!(power_key_held_at_boot_requires_a_new_press);
fn power_key_held_at_boot_requires_a_new_press(id: &str) {
    let mut board = start(id);
    board.set_key(0, true);
    run(&mut board, 5000);
    board.set_key(0, false);
    run(&mut board, 500);
    ask(&mut board, "get_properties 2 1", "result 2 1 0 false");
    assert_eq!(
        board.fan.borrow().run_episodes,
        0,
        "held key started the fan"
    );

    press(&mut board, 0, 150);
    ask(&mut board, "get_properties 2 1", "result 2 1 0 true");
    assert_eq!(board.fan.borrow().run_episodes, 1, "fresh press was lost");
}

#[path = "segmented/resource_registers.rs"]
mod resource_registers;
