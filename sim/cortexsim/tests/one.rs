//! 4, 4 Pro and Smartmi share one program, 3H, Elite and the 4 with an STM32 another. Each
//! finds its board by what answers on which pins, and the file names the board as well.

mod common;
mod image;

use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::Stop;
use cortexsim_purifier::board::AfterReset;
use cortexsim_purifier::product::{Product, ProductBoard, ProductOptions};

/// Where the file names its board.
const fn tag(f412: bool) -> u32 {
    if f412 { 0x0803_FFE8 } else { 0x0803_BC78 }
}
const NONE: [u8; 24] = [0xFF; 24];

/// The boards with each program, and where it begins.
const PROGRAMS: [(&[&str], u32); 2] = [(&["mb5", "vb4", "za1"], 0x0800_8000), (&["meb1", "mb5a"], 0x0800_C400)];

fn f412(id: &str) -> bool {
    PROGRAMS[1].0.contains(&id)
}

fn name(id: &str) -> [u8; 24] {
    let mut out = [0; 24];
    let text = format!("{id} stock-loader");
    out[..text.len()].copy_from_slice(text.as_bytes());
    out
}

/// The board of this run. None for the 3H, whose simulated board is another one: its tests
/// are at the end.
fn product() -> Option<&'static Product> {
    let id = std::env::var("SIM_BOARD").ok()?;
    PROGRAMS.iter().any(|(ids, _)| ids.contains(&id.as_str())).then(|| Product::by_id(&id).unwrap())
}

fn board(p: &'static Product, other: Option<[u8; 24]>, after: AfterReset) -> ProductBoard {
    let mut program = p.payload(&image::file().expect("SIM_FILE")).expect("file").to_vec();
    let at = (tag(f412(p.id)) - p.load) as usize;
    assert_eq!(program[at..at + 24], name(p.id));
    if let Some(other) = other {
        program[at..at + 24].copy_from_slice(&other);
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
    for bus in [1, 2, 3] {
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
    // The loaders of the others cannot take each other's files.
    let (page, other) = match p.id {
        "mb5" => (0x0800_7800, name("vb4")),
        "vb4" => (0x0800_7800, name("mb5")),
        _ => return,
    };
    let mut b = board(p, Some(other), AfterReset::Halt);
    let _ = b.run_ms(3000);
    assert_eq!(b.mcu.mem.read32(page), 0xFFFF_FF01);
    assert_eq!(b.reset_log.len(), 1);
    assert_eq!(model(&b), None);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
}

/// What a loader may leave as the clock behind the backup registers, in `RCC_BDCR`: the
/// 3H's has chosen the internal slow one and not enabled it.
const LEFT_BEHIND: [(&str, u32); 4] = [("chosen", 0x200), ("running", 0x8200), ("a crystal", 0x8101), ("the main clock", 0x8300)];

/// Leave it there, with the registers open and closed again.
fn leave_behind(sys: &cortexsim_core::system::System, f4: bool, value: u32) {
    let (enable, bits, bdcr) = if f4 { (0x4002_3840, 1 << 28 | 1 << 10, 0x4002_3870) } else { (0x4002_101C, 3 << 27, 0x4002_1020) };
    sys.p.write(sys, enable, 4, bits);
    let power = sys.p.probe_read(sys, 0x4000_7000, 4);
    sys.p.write(sys, 0x4000_7000, 4, power | 1 << 8);
    sys.p.write(sys, bdcr, 4, value);
    assert_eq!(sys.p.probe_read(sys, bdcr, 4) & 0x8300, value & 0x8300);
    sys.p.write(sys, 0x4000_7000, 4, power);
}

/// The board and the count of failed starts, in registers behind that clock.
fn noted(sys: &cortexsim_core::system::System, f4: bool) -> [u32; 2] {
    let at = if f4 { [0x4000_2884, 0x4000_2870] } else { [0x4000_6C4C, 0x4000_6C24] };
    at.map(|at| sys.p.probe_read(sys, at, 4))
}

#[test]
fn keeps_its_notes_whatever_clock_the_loader_has_chosen() {
    let Some(p) = product() else { return };
    let kind = 1 + ["mb5", "vb4", "za1", "meb1", "mb5a"].iter().position(|id| *id == p.id).unwrap() as u32;
    for (name, value) in LEFT_BEHIND {
        let mut b = board(p, None, AfterReset::Halt);
        let sys = b.mcu.sys.clone();
        leave_behind(&sys, f412(p.id), value);
        run(&mut b, 3000);
        assert_eq!(model(&b), Some(expected(p.id)), "{name}");
        assert_eq!(noted(&sys, f412(p.id)), [kind, 0xB07A], "{name}");
    }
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

/// Everything but the name and what each loader needs is the same.
#[test]
fn the_program_is_the_shared_one() {
    let Some(p) = product() else { return };
    let part = |q: &Product, file: &[u8]| {
        let (_, base) = PROGRAMS[usize::from(f412(q.id))];
        q.payload(file).unwrap()[(base - q.load) as usize..(tag(f412(q.id)) - q.load) as usize].to_vec()
    };
    let path = std::env::var("SIM_FILE").unwrap();
    let ours = part(p, &std::fs::read(&path).unwrap());
    for id in PROGRAMS[usize::from(f412(p.id))].0 {
        let Ok(other) = std::fs::read(path.replace(&format!("{}.bin", p.id), &format!("{id}.bin"))) else { continue };
        assert!(ours == part(Product::by_id(id).unwrap(), &other), "{id} differs");
    }
}

/// The 3H with its file, or with another name in it. The file is loaded with its header.
fn three(name_in_file: Option<[u8; 24]>) -> Option<common::Sim> {
    const SLOT: u32 = 0x0800_C000;
    let mut s = common::prepare_link()?;
    if let Some(other) = name_in_file {
        assert_eq!(s.b.elf.segments[0].paddr, SLOT);
        assert_eq!((0..24).map(|i| s.b.mcu.mem.read8(tag(true) + i)).collect::<Vec<_>>(), name("mb3"));
        s.b.mcu.load(&other, tag(true));
    }
    Some(s)
}

fn three_is_up(s: &common::Sim, how: &str) {
    assert_eq!(s.b.host.first("model").map(|l| l.1.as_str()), Some("model zhimi.airpurifier.mb3"), "{how}");
}

#[test]
fn the_3h_is_found_by_its_parts_or_by_the_name() {
    let Some(mut s) = three(Some(NONE)) else { return };
    s.run_ms(3000);
    three_is_up(&s, "no name");
    let mut s = three(None).unwrap();
    s.b.mcu.sys.p.f4.i2c_devs.borrow_mut().iter_mut().for_each(Vec::clear);
    s.run_ms(5000);
    three_is_up(&s, "nothing answers");
    for bus in [1, 2, 3] {
        let mut s = three(None).unwrap();
        let sys = s.b.mcu.sys.clone();
        sys.p.f4.i2c_hold(&sys, bus, u32::MAX);
        s.run_ms(5000);
        three_is_up(&s, "a blocked bus");
    }
}

#[test]
fn the_3h_keeps_its_notes_whatever_clock_the_loader_has_chosen() {
    for (name, value) in LEFT_BEHIND {
        let Some(mut s) = three(None) else { return };
        let sys = s.b.mcu.sys.clone();
        leave_behind(&sys, true, value);
        s.run_ms(3000);
        three_is_up(&s, name);
        assert_eq!(noted(&sys, true), [6, 0xB07A], "{name}");
    }
}

#[test]
fn an_unknown_3h_stays_still() {
    let Some(mut s) = three(Some(NONE)) else { return };
    s.b.mcu.sys.p.f4.i2c_devs.borrow_mut().iter_mut().for_each(Vec::clear);
    s.run_ms(10_000);
    assert!(s.b.host.first("model").is_none());
    assert!(s.b.reset_log.is_empty(), "{:?}", s.b.reset_log);
    assert_eq!(s.clock(), 0);
}

/// The file of a 4 with an STM32 fits the same slot: nothing is driven, and the loader can
/// take the right one.
#[test]
fn a_3h_with_the_file_of_a_4_goes_back_to_the_loader() {
    let Some(mut s) = three(Some(name("mb5a"))) else { return };
    let _ = s.b.run_ms(3000);
    assert_eq!(s.read8(0x0800_8000), 1);
    assert_eq!(s.b.reset_log.len(), 1);
    assert!(s.b.host.first("model").is_none());
    assert_eq!(s.clock(), 0);
}

#[test]
fn the_program_of_the_3h_is_the_shared_one() {
    if std::env::var("SIM_BOARD").as_deref() != Ok("mb3") {
        return;
    }
    let (_, base) = PROGRAMS[1];
    let path = std::env::var("SIM_FILE").unwrap();
    // The file begins with its header, 512 bytes before the vectors at 0x0800_C200.
    let slot = std::fs::read(&path).unwrap();
    let ours = &slot[(base - 0x0800_C000) as usize..(tag(true) - 0x0800_C000) as usize];
    for id in PROGRAMS[1].0 {
        let Ok(other) = std::fs::read(path.replace("app-3h.slot.bin", &format!("{id}.bin"))) else { continue };
        let p = Product::by_id(id).unwrap();
        let theirs = &p.payload(&other).unwrap()[(base - p.load) as usize..(tag(true) - p.load) as usize];
        assert!(ours == theirs, "{id} differs");
    }
}
