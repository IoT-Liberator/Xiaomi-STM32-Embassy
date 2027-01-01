//! Run only through composition_trial.sh. Attach the synthetic product
//! to AC-M6-B01. The fixture fixes the expected addresses and values.
use cortexsim_core::{cpu::Memory, mcu::Stop};
use firmware_scenarios::{
    assembly::{ProductBoard, ProductOptions, MB3},
    devices::fan::FanParams,
    elf::{Elf, Segment},
};
use std::fs;

#[path = "composition/factory.rs"]
mod factory;
#[path = "composition/sparse.rs"]
mod sparse;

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

fn native_image(image: &str, elf: &str) -> Elf {
    let image = fs::read(image).expect("native slot image");
    let mut elf = Elf::parse(&fs::read(elf).expect("ELF input")).expect("ELF");
    let word = |offset: usize| u32::from_le_bytes(image[offset..offset + 4].try_into().unwrap());
    assert!((1024..=208 * 1024).contains(&image.len()));
    assert_eq!(word(4) as usize, image.len(), "native stored length");
    assert!(image[8..512].iter().all(|&b| b == 0xff), "native padding");

    // Independent bitwise verifier for the native loader's reflected CRC32:
    // zero initial value, no final XOR. The packer uses a nibble table.
    let mut crc = 0u32;
    for &byte in &image[8..] {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let polynomial = if crc & 1 == 0 { 0 } else { 0xedb8_8320 };
            crc = (crc >> 1) ^ polynomial;
        }
    }
    assert_ne!(crc, 0);
    assert_eq!(word(0), crc, "native slot CRC");
    for vector in [512, 1024] {
        let stack = word(vector);
        assert!(stack.is_multiple_of(8) && (0x2000_0008..=0x2003_fff0).contains(&stack));
        let reset = word(vector + 4);
        assert_eq!(reset & 1, 1, "Thumb reset vector");
        assert!((RUNTIME_VTOR..SLOT + image.len() as u32).contains(&(reset & !1)));
    }
    assert_eq!(word(512), word(1024), "early and runtime stack pointers");

    for address in [EARLY_VTOR, RUNTIME_VTOR] {
        assert!(
            elf.segments.iter().any(|segment| segment.paddr == address),
            "ELF missing vector segment at {address:#x}"
        );
    }
    for segment in &elf.segments {
        let start = usize::try_from(segment.paddr.checked_sub(SLOT).expect("flash segment"))
            .expect("slot offset");
        assert!(start >= 512, "ELF overlaps the native header");
        assert_eq!(
            &image[start..start + segment.data.len()],
            &segment.data,
            "native segment at {:#x} differs from ELF",
            segment.paddr
        );
    }
    elf.segments = vec![Segment {
        paddr: SLOT,
        data: image,
    }];
    elf
}

fn boot(
    image: &str,
    elf: &str,
    eeprom: Vec<u8>,
    factory_layout: Option<factory::Layout>,
) -> ProductBoard {
    let mut board = ProductBoard::from_image(
        &MB3,
        native_image(image, elf),
        EARLY_VTOR,
        ProductOptions {
            eeprom: Some(eeprom),
            fan: FanParams::direct_feedback(),
            ..ProductOptions::streaming()
        },
    )
    .expect("AC-M6-B01 simulator");
    board.set_pm25(0);
    if let Some(layout) = factory_layout {
        factory::prepare_host(&mut board, layout);
    }
    assert_eq!(vector_table(&board), EARLY_VTOR);
    run(&mut board, 3_000);
    assert_eq!(vector_table(&board), RUNTIME_VTOR);
    assert_eq!(board.mcu.mem.read32(0x0800_0000), u32::MAX);
    match factory_layout {
        Some(layout) => factory::assert_startup(&board, layout),
        None => assert_eq!(board.host.lines.first().expect("startup model").1, MODEL),
    }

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
        panic!("usage: composition oled|headless|factory-direct|factory-indexed|without-panel-and-reader IMAGE ELF");
    };
    let has_oled = match display.as_str() {
        "oled" => true,
        "headless" | "without-panel-and-reader" => false,
        "sparse-crc" => return sparse::check(image, elf, factory::Layout::Direct),
        "sparse-bytes" => return sparse::check(image, elf, factory::Layout::Indexed),
        "factory-direct" => return factory::check(image, elf, factory::Layout::Direct),
        "factory-indexed" => return factory::check(image, elf, factory::Layout::Indexed),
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
    let mut board = boot(image, elf, eeprom, None);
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
    let mut board = boot(image, elf, saved, None);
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
    assert_eq!(caps & 32 != 0, has_oled, "pairing-window capability");
    if !has_oled {
        assert_eq!(
            ask(&mut board, "set_properties 91 20 \"180\""),
            "result 91 20 -4003"
        );
    }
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
    board.set_dedicated_touch(true);
    run(&mut board, 3_150);
    board.set_dedicated_touch(false);
    run(&mut board, 250);
    assert_eq!(ask(&mut board, "get_properties 2 1"), "result 2 1 0 false");
    assert_eq!(board.fan.borrow().clock_hz(), 0);

    if display == "without-panel-and-reader" {
        use firmware_scenarios::assembly::Display;
        assert!(matches!(board.display, Display::None));
        assert!(board.rfid.is_none());
        assert_eq!(ask(&mut board, "set_properties 2 1 true"), "result 2 1 0");
        run(&mut board, 3_000);
        assert!(board.fan.borrow().clock_hz() > 0);
        board.set_guard(true);
        run(&mut board, 25);
        assert_eq!(
            board.fan.borrow().clock_hz(),
            0,
            "door interlock without a reader"
        );
        println!("PASS: {display}: neither peripheral claimed; EEPROM, radio, touch and door interlock remained active");
        return;
    }

    let oled = board.ssd1327().borrow();
    if has_oled {
        assert!(oled.cmd_bytes > 0 && oled.data_bytes >= 6_144);
    } else {
        assert_eq!((oled.cmd_bytes, oled.data_bytes), (0, 0));
        assert_eq!(oled.resets, 0);
    }
    println!(
        "PASS: {display}: numeric command/feedback, whole-Hz motor, local key, Identify and display bus ({} command, {} data bytes)",
        oled.cmd_bytes, oled.data_bytes
    );
}
