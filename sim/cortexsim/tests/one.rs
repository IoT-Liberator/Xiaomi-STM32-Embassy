//! 4, 4 Pro and Smartmi share one program. It finds its board by what answers on which
//! pins, and the file names the board as well.

mod image;

use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::Stop;
use cortexsim_purifier::board::AfterReset;
use cortexsim_purifier::product::{Product, ProductBoard, ProductOptions};

/// Where the file names its board.
const TAG: u32 = 0x0803_BC80;
const SHARED: u32 = 0x0800_8000;
const NONE: &[u8; 16] = &[0xFF; 16];

/// The board of this run, unless it is one with a program of its own.
fn product() -> Option<&'static Product> {
    let id = std::env::var("SIM_BOARD").ok()?;
    ["mb5", "vb4", "za1"].contains(&id.as_str()).then(|| Product::by_id(&id).unwrap())
}

fn board(p: &'static Product, tag: Option<&[u8; 16]>, after: AfterReset) -> ProductBoard {
    let mut program = p.payload(&image::file().expect("SIM_FILE")).expect("file").to_vec();
    let at = (TAG - p.load) as usize;
    assert_eq!(&program[at..at + 16], format!("{} stock-loader", p.id).as_bytes());
    if let Some(tag) = tag {
        program[at..at + 16].copy_from_slice(tag);
    }
    let o = ProductOptions { after_reset: after, ..Default::default() };
    ProductBoard::from_payload(p, &program, o).expect("board")
}

fn run(b: &mut ProductBoard, ms: u64) {
    assert_eq!(b.run_ms(ms), Stop::Reached);
    let e = b.mcu.sys.strict.errors.borrow();
    assert!(e.is_empty(), "unmapped/unmodelled: {:?}", &e[..e.len().min(4)]);
}

fn model(b: &ProductBoard) -> Option<String> {
    b.host.first("model").map(|l| l.1.clone())
}

fn expected(id: &str) -> String {
    let name = if id == "za1" { "airpurifier" } else { "airp" };
    format!("model zhimi.{name}.{id}")
}

fn dead(b: &ProductBoard) {
    b.mcu.sys.p.f4.i2c_devs.borrow_mut().iter_mut().for_each(Vec::clear);
}

#[test]
fn finds_the_board_without_a_name_in_the_file() {
    let Some(p) = product() else { return };
    let mut b = board(p, Some(NONE), AfterReset::Halt);
    run(&mut b, 3000);
    assert_eq!(model(&b), Some(expected(p.id)));
}

#[test]
fn takes_the_name_in_the_file_when_nothing_answers() {
    let Some(p) = product() else { return };
    let mut b = board(p, None, AfterReset::Halt);
    dead(&b);
    run(&mut b, 5000);
    assert_eq!(model(&b), Some(expected(p.id)));
}

/// Sensor and memory are silent while they measure or write.
#[test]
fn a_blocked_bus_does_not_make_another_board_of_it() {
    let Some(p) = product() else { return };
    for bus in [1, 2] {
        let mut b = board(p, None, AfterReset::Halt);
        let sys = b.mcu.sys.clone();
        sys.p.f4.i2c_hold(&sys, bus, u32::MAX);
        run(&mut b, 5000);
        assert_eq!(model(&b), Some(expected(p.id)), "bus {bus}");
    }
}

/// Nothing is driven, and the loader can take the right file.
#[test]
fn a_file_for_another_board_goes_back_to_the_loader() {
    let Some(p) = product() else { return };
    let page = if p.id == "mb5" || p.id == "vb4" { 0x0800_7800 } else { return };
    let other = if p.id == "mb5" { b"vb4 stock-loader" } else { b"mb5 stock-loader" };
    let mut b = board(p, Some(other), AfterReset::Halt);
    let _ = b.run_ms(3000);
    assert_eq!(b.mcu.mem.read32(page), 0xFFFF_FF01);
    assert_eq!(b.reset_log.len(), 1);
    assert_eq!(model(&b), None);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
}

#[test]
fn an_unknown_board_stays_still() {
    let Some(p) = product() else { return };
    let mut b = board(p, Some(NONE), AfterReset::Halt);
    dead(&b);
    run(&mut b, 10_000);
    assert_eq!(model(&b), None);
    assert!(b.reset_log.is_empty(), "{:?}", b.reset_log);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
}

/// Everything but the name and what this loader needs is the same in all three.
#[test]
fn the_program_is_the_shared_one() {
    let Some(p) = product() else { return };
    let file = image::file().expect("SIM_FILE");
    let program = &p.payload(&file).unwrap()[(SHARED - p.load) as usize..(TAG - p.load) as usize];
    for id in ["mb5", "vb4", "za1"] {
        let Ok(path) = std::env::var("SIM_FILE") else { return };
        let q = Product::by_id(id).unwrap();
        let Ok(other) = std::fs::read(path.replace(p.id, id)) else { continue };
        let other = &q.payload(&other).unwrap()[(SHARED - q.load) as usize..(TAG - q.load) as usize];
        assert!(program == other, "{id} differs");
    }
}
