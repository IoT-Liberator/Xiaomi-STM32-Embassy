//! Literal Factory expectations for two numeric layouts on the same board.
use super::{ask, boot, run, MODEL, POWER};
use firmware_scenarios::{
    assembly::ProductBoard,
    devices::{filter_tag, Password},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Layout {
    Direct,
    Indexed,
}

pub(super) fn prepare_host(board: &mut ProductBoard, layout: Layout) {
    board.host.mac = Some("020000000001".into());
    board.host.country = Some("EU".into());
    board.host.network = "cloud".into();
    if let (Layout::Indexed, Some(reader)) = (layout, &board.rfid) {
        let mut tag = filter_tag([4, 17, 18, 19, 20, 21, 22], Password::Any);
        tag.set_word(8, 2 * 86400);
        reader.borrow_mut().tag = Some(tag);
    }
}

pub(super) fn assert_startup(board: &ProductBoard, layout: Layout) {
    let model_index = board
        .host
        .lines
        .iter()
        .position(|(_, line)| line == MODEL)
        .expect("synthetic radio model announcement");
    let preamble = &board.host.lines[..model_index];
    assert_eq!(
        preamble.len(),
        if layout == Layout::Indexed { 5 } else { 0 }
    );
    for ((at, line), due) in preamble.iter().zip([50u64, 560, 1070, 1580, 2090]) {
        assert_eq!(line, "get_down");
        assert!(
            (due..=due + 40).contains(at),
            "factory boot poll {at} outside {due}..={}",
            due + 40
        );
    }
    let at = board.host.lines[model_index].0;
    let due = if layout == Layout::Indexed {
        2290
    } else {
        2270
    };
    assert!(
        (due..=due + 40).contains(&at),
        "model at {at} outside {due}..={}",
        due + 40
    );
    for (time, line) in &board.host.lines {
        println!("BOOT {time} {line}");
    }
}

pub(super) fn check(image: &str, elf: &str, layout: Layout) {
    let mut ee = vec![0xff; 8192];
    ee[0x20..0x30].copy_from_slice(b"smartmi_air_ma4\0");
    ee[POWER..POWER + 4].copy_from_slice(&0u32.to_le_bytes());
    let mut board = boot(image, elf, ee, Some(layout));
    assert!(board.rfid.is_some());
    if layout == Layout::Indexed {
        check_indexed(&mut board);
        check_extensions(&mut board);
        return;
    }
    assert_eq!(
        ask(&mut board, "get_properties 4 1 4 3"),
        "result 4 1 -4004 4 3 -4004"
    );
    assert!(board
        .host
        .lines
        .iter()
        .any(|(_, line)| line == "mcu_version 0006"));
    assert!(board
        .host
        .lines
        .iter()
        .any(|(_, line)| line == "ble_config set 2819 1234"));
    assert_eq!(
        ask(&mut board, "get_properties 2 1 7 1"),
        "result 2 1 0 false 7 1 0 true"
    );
    assert_eq!(
        ask(&mut board, "set_properties 2 1 true 2 4 2 9 3 937 9 4 120"),
        "result 2 1 0 2 4 0 9 3 0 9 4 0"
    );
    run(&mut board, 3_000);
    assert_eq!(board.fan.borrow().clock_hz(), 234);
    assert_eq!(
        &board.ee.borrow().image()[POWER..POWER + 4],
        &1u32.to_le_bytes()
    );
    let count = ask(&mut board, "get_properties 9 4");
    let remaining: u32 = count
        .strip_prefix("result 9 4 0 ")
        .unwrap()
        .parse()
        .unwrap();
    assert!((112..120).contains(&remaining));
    assert_eq!(ask(&mut board, "set_properties 7 1 false"), "result 7 1 0");
    assert_eq!(ask(&mut board, "get_properties 7 1"), "result 7 1 0 false");
    run(&mut board, 400);
    assert!(
        !board.ssd1327().borrow().on,
        "display command had no physical simulated effect"
    );
    assert_eq!(ask(&mut board, "set_properties 7 1 true"), "result 7 1 0");
    assert_eq!(ask(&mut board, "get_properties 7 1"), "result 7 1 0 true");
    run(&mut board, 400);
    assert!(board.ssd1327().borrow().on);
    board.set_dedicated_touch(true);
    run(&mut board, 3_150);
    board.set_dedicated_touch(false);
    run(&mut board, 250);
    assert_eq!(ask(&mut board, "get_properties 2 1"), "result 2 1 0 false");
    assert_eq!(board.fan.borrow().clock_hz(), 0);
    let at = board.host.lines.len();
    run(&mut board, 2500);
    assert!(
        board.host.lines[at..]
            .iter()
            .filter(|(_, s)| s == "get_down")
            .count()
            >= 3
    );
    let reports: Vec<_> = board
        .host
        .lines
        .iter()
        .filter(|(_, l)| l.starts_with("properties_changed "))
        .collect();
    for report in &reports {
        println!("REPORT {report:?}");
    }
    assert!(reports
        .iter()
        .any(|(_, line)| line.contains(" 7 1 ") && line.contains(" 7 2 ")));
    assert!(board.ssd1327().borrow().data_bytes >= 6_144);
    check_extensions(&mut board);
    println!(
        "PASS: factory-direct: startup, timer, EEPROM, motor, OLED, local touch and unavailable wear"
    );
}

fn check_indexed(board: &mut ProductBoard) {
    assert_eq!(board.host.lines[0].1, "get_down");
    assert!(board
        .host
        .lines
        .iter()
        .any(|(_, line)| line == "mcu_version 0058"));
    assert!(board
        .host
        .lines
        .iter()
        .any(|(_, line)| line == "ble_config set 5251 0058"));
    run(board, 4500);
    assert_eq!(
        ask(board, "get_properties 9 10 4 3"),
        "result 9 10 0 2 4 3 0 2"
    );
    assert_eq!(
        ask(board, "set_properties 9 10 44 11 4 120"),
        "result 9 10 0 11 4 0"
    );
    assert_eq!(
        ask(board, "get_properties 9 10 11 4"),
        "result 9 10 0 2 11 4 0 120"
    );
    assert_eq!(ask(board, "action 4 1"), "result 4 1 0");
    run(board, 3000);
    assert_eq!(
        board
            .rfid
            .as_ref()
            .unwrap()
            .borrow()
            .tag
            .as_ref()
            .unwrap()
            .word(8),
        0
    );
    assert_eq!(ask(board, "get_properties 4 3"), "result 4 3 0 0");
    board.set_guard(true);
    run(board, 400);
    assert_eq!(ask(board, "action 4 1"), "result 4 1 -4004");
    assert_eq!(
        ask(board, "get_properties 4 1 4 3 4 4"),
        "result 4 1 -4004 4 3 -4004 4 4 -4004"
    );

    run(board, 8_000);
    let count = ask(board, "get_properties 11 4");
    let remaining: u32 = count
        .strip_prefix("result 11 4 0 ")
        .unwrap()
        .parse()
        .unwrap();
    assert!(matches!(remaining, 100 | 110));
    for (t, line) in board
        .host
        .lines
        .iter()
        .filter(|(_, l)| l.starts_with("properties_changed "))
    {
        println!("REPORT {t} {line}");
    }
    assert!(board
        .host
        .lines
        .iter()
        .any(|(_, line)| line.starts_with("properties_changed 2 1 ")
            && line.contains(" 13 2 ")
            && line.contains(" 14 1 ")));
    println!(
        "PASS: factory-indexed: startup, timer, region echo and current-tag guarded RFID reset"
    );
}

// The timed OEM exchange above is unchanged until a companion opts in.
// The fitted display and buffered sensor tasks still provide their services.
fn check_extensions(board: &mut ProductBoard) {
    let range = "range_get 91 62 91 21 1";
    assert_eq!(ask(board, range), "result 91 62 -4004");
    assert_eq!(ask(board, "get_properties 91 1"), "result 91 1 0 1");
    assert_eq!(ask(board, range), "result 91 62 0 \"1,91,21,1,0,600,1,0\"");
    assert!(ask(board, "air_get 91 50").starts_with("result 91 50 0 \""));
    assert!(ask(board, "get_properties 91 40").starts_with("result 91 40 0 \""));
    assert_eq!(
        ask(board, "get_properties 91 60 91 63"),
        "result 91 60 0 2 91 63 0 1"
    );
}
