//! Run only through composition_trial.sh. Attach the synthetic product
//! to AC-M6-B01. The fixture fixes the expected addresses and values.
use cortexsim_core::{cpu::Memory, mcu::Stop};
use firmware_scenarios::{
    assembly::{ProductBoard, ProductOptions, MB3},
    devices::fan::FanParams,
    elf::{Elf, Segment},
};
use std::fs;

const SLOT: u32 = 0x0800_C000;
const EARLY_VTOR: u32 = 0x0800_C200;
const RUNTIME_VTOR: u32 = 0x0800_C400;
const VTOR: u32 = 0xE000_ED08;
// Independent offsets in the full-record EEPROM image.
const POWER: usize = 0x01E0;
const FAVORITE: usize = 0x0218;
const RUNNING_SECONDS: usize = 0x0048;
const VOLUME: usize = 0x0248;
const AQI_SUM: usize = 0x024C;
const AQI_SAMPLES: usize = 0x0250;
const MODEL: &str = "model example.airpurifier.synth";

fn vector_table(board: &ProductBoard) -> u32 {
    let sys = &board.mcu.sys;
    sys.p.probe_read(sys, VTOR, 4)
}

fn run(board: &mut ProductBoard, ms: u64) {
    assert_eq!(board.run_ms(ms), Stop::Reached);
    assert!(board.reset_log.is_empty(), "unexpected MCU reset");
    let errors = board.mcu.sys.strict.errors.borrow();
    assert!(errors.is_empty(), "unmodelled accesses: {errors:?}");
}

fn ask(board: &mut ProductBoard, command: &str) -> String {
    let first = board.host.lines.len();
    board.host.queue.push_back(format!("down {command}"));
    for _ in 0..100 {
        run(board, 20);
        if let Some(reply) = firmware_scenarios::command_reply(&board.host.lines[first..]) {
            println!("{command} -> {reply}");
            return reply.to_owned();
        }
    }
    panic!("no reply to {command:?}");
}

fn boot(image: &str, elf: &str, eeprom: Vec<u8>) -> ProductBoard {
    let mut image_metadata = Elf::parse(&fs::read(elf).expect("ELF input")).expect("ELF");
    image_metadata.segments = vec![Segment {
        paddr: SLOT,
        data: fs::read(image).expect("native slot image"),
    }];
    let mut board = ProductBoard::from_image(
        &MB3,
        image_metadata,
        EARLY_VTOR,
        ProductOptions {
            eeprom: Some(eeprom),
            fan: FanParams::direct_feedback(),
            ..ProductOptions::streaming()
        },
    )
    .expect("AC-M6-B01 simulator");
    board.pms.borrow_mut().pm25 = 0;
    assert_eq!(vector_table(&board), EARLY_VTOR);
    run(&mut board, 3_000);
    assert_eq!(vector_table(&board), RUNTIME_VTOR);
    assert_eq!(board.mcu.mem.read32(0x0800_0000), u32::MAX);
    assert_eq!(board.host.lines.first().expect("startup model").1, MODEL);

    board
}

/// The raw record writer must still operate when the radio has no V17 cache.
fn check_running_window(board: &mut ProductBoard) {
    run(board, 310_000);
    let eeprom = board.ee.borrow();
    let word =
        |offset: usize| u32::from_le_bytes(eeprom.image()[offset..offset + 4].try_into().unwrap());
    assert_eq!(word(RUNNING_SECONDS), 1_000);
    assert_eq!(word(VOLUME), 21);
    assert_eq!(word(AQI_SUM), 20, "clean air contributes zero");
    assert_eq!(word(AQI_SAMPLES), 31);
    assert_eq!(word(FAVORITE), 937);
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [display, image, elf] = args.as_slice() else {
        panic!("usage: composition oled|headless IMAGE ELF");
    };
    let has_oled = match display.as_str() {
        "oled" => true,
        "headless" => false,
        _ => panic!("unknown display selection"),
    };

    let mut eeprom = vec![0xff; 8192];
    eeprom[0x20..0x30].copy_from_slice(b"smartmi_air_ma4\0");
    eeprom[POWER..POWER + 4].copy_from_slice(&0u32.to_le_bytes());
    for (offset, start) in [
        (RUNNING_SECONDS, 700u32),
        (VOLUME, 10),
        (AQI_SUM, 20),
        (AQI_SAMPLES, 30),
    ] {
        eeprom[offset..offset + 4].copy_from_slice(&start.to_le_bytes());
    }
    let mut board = boot(image, elf, eeprom);
    assert_eq!(ask(&mut board, "get_properties 2 1"), "result 2 1 0 false");
    assert_eq!(
        &board.ee.borrow().image()[FAVORITE..FAVORITE + 4],
        &[0xff; 4]
    );
    assert_eq!(
        ask(&mut board, "set_properties 2 1 true 2 4 2 9 3 937"),
        "result 2 1 0 2 4 0 9 3 0"
    );
    assert_eq!(
        ask(&mut board, "get_properties 2 1 2 4 9 3"),
        "result 2 1 0 true 2 4 0 2 9 3 0 937"
    );
    run(&mut board, 3_000);
    assert_eq!(
        board.fan.borrow().clock_hz(),
        234,
        "937 RPM on whole-Hz drive"
    );
    assert_eq!(
        &board.ee.borrow().image()[POWER..POWER + 4],
        &1u32.to_le_bytes(),
        "the full-record EEPROM stores the numeric power command"
    );
    assert_eq!(
        &board.ee.borrow().image()[FAVORITE..FAVORITE + 4],
        &937u32.to_le_bytes(),
        "the full-record EEPROM stores the requested RPM before timer rounding"
    );
    // Only the EEPROM image survives this cold start. A live GET before
    // restart cannot distinguish an accepted write from a persisted one.
    let saved = board.ee.borrow().image().to_vec();
    drop(board);
    let mut board = boot(image, elf, saved);
    assert_eq!(
        ask(&mut board, "get_properties 2 1 2 4 9 3"),
        "result 2 1 0 true 2 4 0 2 9 3 0 937"
    );
    run(&mut board, 3_000);
    assert_eq!(board.fan.borrow().clock_hz(), 234);
    let speed = ask(&mut board, "get_properties 9 1")
        .strip_prefix("result 9 1 0 ")
        .expect("fault-free measured RPM")
        .parse::<u32>()
        .expect("numeric measured RPM");
    assert!((850..=1_050).contains(&speed), "measured RPM {speed}");

    assert_eq!(ask(&mut board, "get_properties 91 1"), "result 91 1 0 1");
    assert_eq!(
        ask(&mut board, "range_get 91 62 9 3 1"),
        "result 91 62 0 \"1,9,3,1,300,2200,1,0\""
    );

    let caps = ask(&mut board, "get_properties 91 2")
        .strip_prefix("result 91 2 0 ")
        .expect("extension capabilities")
        .parse::<u16>()
        .expect("numeric capabilities");
    assert_eq!(caps & 1 != 0, has_oled, "pairing-code capability");
    if has_oled {
        assert_eq!(ask(&mut board, "set_properties 7 2 2"), "result 7 2 0");
        assert_eq!(ask(&mut board, "get_properties 7 2"), "result 7 2 0 2");
    } else {
        assert_eq!(ask(&mut board, "set_properties 7 2 2"), "result 7 2 -4003");
        assert_eq!(ask(&mut board, "get_properties 7 2"), "result 7 2 -4001");
    }

    check_running_window(&mut board);
    let start_ps = board.mcu.ns() * 1_000;
    assert_eq!(ask(&mut board, "set_properties 91 21 5"), "result 91 21 0");
    run(&mut board, 250);
    assert!(
        board
            .buzzer
            .borrow()
            .toggling_ps(start_ps, board.mcu.ns() * 1_000)
            > 0
    );
    assert_eq!(ask(&mut board, "set_properties 91 21 0"), "result 91 21 0");

    // A long independent touch is the existing local power gesture.
    board.set_pad(true);
    run(&mut board, 3_150);
    board.set_pad(false);
    run(&mut board, 250);
    assert_eq!(ask(&mut board, "get_properties 2 1"), "result 2 1 0 false");
    assert_eq!(board.fan.borrow().clock_hz(), 0);

    let oled = board.oled().borrow();
    if has_oled {
        assert!(oled.cmd_bytes > 0 && oled.data_bytes >= 6_144);
    } else {
        assert_eq!((oled.cmd_bytes, oled.data_bytes), (0, 0));
        assert_eq!(oled.resets, 0);
    }
    println!(
        "PASS: {display}: numeric command/feedback, whole-Hz motor, local key, Identify and display bus ({} command, {} data bytes)",
        oled.cmd_bytes,
        oled.data_bytes
    );
}
