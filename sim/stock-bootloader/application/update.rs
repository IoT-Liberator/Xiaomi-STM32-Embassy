//! Enter the packed update handler directly, then run the captured loader
//! through the resulting reset. Match the handler against the ELF first.
use super::*;
use object::{Object, ObjectSection, ObjectSymbol, SymbolKind};

fn address(slot: &[u8]) -> u32 {
    let path = input(
        "AP3H_PACKED_ELF",
        "mcu/target/mb3/thumbv7em-none-eabihf/release/purifier",
    );
    let bytes = std::fs::read(path).expect("missing packed ELF");
    let elf = object::File::parse(&*bytes).expect("invalid packed ELF");
    assert!(elf.is_little_endian() && !elf.is_64());
    let function = elf
        .symbol_by_name("update_entry_enter")
        .expect("missing update entry");
    assert_eq!(function.kind(), SymbolKind::Text);
    assert!(function.size() > 0);
    let section = elf
        .section_by_index(function.section_index().unwrap())
        .unwrap();
    let start = function.address() & !1;
    let code = section
        .data_range(start, function.size())
        .unwrap()
        .expect("entry outside section");
    let offset = (start as u32).checked_sub(PRIMARY).unwrap() as usize;
    assert!(
        slot.get(offset..offset + code.len()) == Some(code),
        "ELF and slot disagree"
    );
    start as u32 | 1
}

fn ready(slot: &[u8]) -> Machine {
    let mut m = handoff::ready(slot);
    // A real update runs with the fan peripheral clocked.
    let enabled = m.reg(RCC + 0x40);
    m.mcu.mem.write32(RCC + 0x40, enabled | 1 << 3);
    m.mcu.cpu.regs.r[15] = address(slot);
    m
}

fn request(m: &mut Machine) {
    assert_ne!(record(m), encoded(0));
    assert_eq!(m.run(), Exit::Reset);
    assert_eq!(record(m), encoded(0));
    assert_eq!(
        m.changes.operations,
        [Operation::Erase(2), Operation::Program(FLAG, 1)]
    );
}

fn resume(m: &mut Machine, slot: &[u8], polls: usize) {
    m.host = Host::silent();
    m.stop_at_app = true;
    m.reboot(false);
    let history = m.follow();
    assert_eq!(history.last().unwrap().0, Exit::Entry);
    assert_eq!(m.host.polls.len(), polls);
    assert_eq!(m.flag(), 0);
    if polls == 0 {
        assert_eq!(history[0].1, Changes::default());
    } else {
        assert_eq!(
            history[0].1.operations,
            [Operation::Erase(2), Operation::Program(FLAG, 0)]
        );
    }
    assert!(m.matches(PRIMARY, slot));
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn handover_requests_a_full_update_window() {
    let slot = packed();
    let mut m = ready(&slot);
    request(&mut m);
    resume(&mut m, &slot, 100);
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn handover_accepts_a_new_slot() {
    let mut m = ready(&packed());
    request(&mut m);
    let offered = staging_slot();
    m.host = Host::offer(offered.clone());
    m.stop_at_app = true;
    m.reboot(false);
    let history = m.follow();
    assert_eq!(history.last().unwrap().0, Exit::Entry);
    assert!(!m.host.polls.is_empty() && m.host.done);
    assert_eq!(history[0].1.erases, [2, 6, 7, 2]);
    assert_eq!(
        history[0].1.bytes(SECONDARY, BASE + SIZE as u32),
        offered.len()
    );
    assert_eq!(history[1].1.erases, [3, 4, 5]);
    assert_eq!(history[1].1.bytes(PRIMARY, SECONDARY), offered.len());
    assert!(m.matches(PRIMARY, &offered) && m.matches(SECONDARY, &offered));
}

/// Mcu::step queues the erase request. The scheduler would apply it on
/// the next run. Drop power at this boundary, with sector 2 still intact.
fn before_erase(m: &mut Machine, slot: &[u8]) {
    let mut trace = Trace::new(m, word(slot, 0x200));
    trace.until(m, 20_000, |_, t| {
        t.writes
            .last()
            .is_some_and(|&(addr, v)| addr == FLASH + 16 && v & 0x1_0002 == 0x1_0002)
    });
    trace.finish(m);
    let requests = m.mcu.sys.p.f4.flash_erase_req.borrow();
    assert_eq!(requests.len(), 1);
    assert_eq!((requests[0].0, requests[0].1), (FLAG, 0x4000));
}

fn interrupted(cut: usize, flag: u8, polls: usize) {
    let slot = packed();
    let mut m = ready(&slot);
    if cut == 0 {
        before_erase(&mut m, &slot);
    } else {
        m.cut = Some(cut);
        assert_eq!(m.run(), Exit::Cut);
    }
    assert_eq!(m.flag(), flag);
    assert_eq!(
        m.changes.operations,
        [Operation::Erase(2), Operation::Program(FLAG, 1)][..cut]
    );
    resume(&mut m, &slot, polls);
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn power_cut_before_sector_erase() {
    interrupted(0, 0, 0)
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn power_cut_after_sector_erase() {
    interrupted(1, 255, 100)
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn power_cut_after_flag_write() {
    interrupted(2, 1, 100)
}
