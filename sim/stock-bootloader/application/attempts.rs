//! Warm resets retain the attempt count. At its limit the slot must return
//! control to the loader without changing the loader's execution context.
use super::super::host::{ACK, CRC_REQ};
use super::*;

fn attempt(initial: u32, returned: bool, expected: u8) {
    const RETURN: u32 = BASE + 0x100;
    const STACK: u32 = RAM + 0x400;
    let slot = packed();
    let sp = word(&slot, 0x200);
    let mut m = isolated(&slot);
    set_record(&mut m, initial);
    m.mcu.mem.write32(SYSTICK, 5);
    let saved: [u32; 8] = std::array::from_fn(|i| 0xaabb_0000 + i as u32);
    m.mcu.cpu.regs.r[4..12].copy_from_slice(&saved);
    m.mcu.cpu.write_msp(STACK);
    m.mcu.cpu.regs.r[14] = RETURN | 1;
    let mut trace = Trace::new(&m, sp);
    trace.until(&mut m, 300, |m, _| m.pc() == RETURN || m.mcu.cpu.sp() == sp);
    trace.finish(&m);
    assert!(trace.only_word_stores);
    assert_eq!(m.pc() == RETURN, returned);
    assert_eq!(record(&m), encoded(expected));
    let mut writes = vec![(RECORD_ADDR, encoded(expected))];
    if returned {
        writes.extend([(VTOR, BASE), (SYSTICK, 7)]);
        assert_eq!(m.mcu.cpu.sp(), STACK);
        assert_eq!(m.mcu.cpu.regs.r[4..12], saved);
    }
    assert_eq!(trace.writes, writes);
    assert_eq!(masked(&m), !returned);
    assert_eq!(m.reg(VTOR), if returned { BASE } else { VECTOR });
    assert_eq!(m.reg(SYSTICK) & 7, if returned { 7 } else { 5 });
}

macro_rules! attempts {
    ($($name:ident => ($initial:expr, $returned:literal, $expected:literal);)*) => {
        $(
            #[test]
            fn $name() {
                attempt($initial, $returned, $expected)
            }
        )*
    };
}
attempts! {
    blank => (0, false, 1);
    erased => (u32::MAX, false, 1);
    bad_complement => (encoded(2) ^ 1, false, 1);
    corrupt => (0x1234_5678, false, 1);
    first => (encoded(0), false, 1);
    second => (encoded(1), false, 2);
    third => (encoded(2), false, 3);
    return_to_loader => (encoded(3), true, 0);
    beyond_limit => (encoded(4), false, 1);
    maximum_count => (encoded(255), false, 1);
}

fn preserves_record(flag: u8, initial: [u8; 16]) {
    let slot = packed();
    let mut m = Machine::new(stock(), flag, &slot, &[], Host::silent());
    m.mcu.load(&initial, RECORD_ADDR);
    if flag != 0 {
        silent_window(&mut m);
        assert!(m.matches(RECORD_ADDR, &initial));
        m.reboot(true);
        assert!(m.matches(RECORD_ADDR, &initial));
    }
    enter(&mut m, &slot);
    assert!(m.matches(RECORD_ADDR, &initial));
}

fn valid() -> [u8; 16] {
    let mut bytes = [0; 16];
    put(&mut bytes, 0, encoded(2));
    bytes
}

fn arbitrary() -> [u8; 16] {
    std::array::from_fn(|i| i as u8)
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn direct_handoff_preserves_record() {
    preserves_record(0, valid())
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn direct_handoff_preserves_arbitrary_ram() {
    preserves_record(0, arbitrary())
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn update_window_preserves_record() {
    preserves_record(1, valid())
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn update_window_preserves_arbitrary_ram() {
    preserves_record(1, arbitrary())
}

fn silent_window(m: &mut Machine) {
    assert_eq!(m.run(), Exit::Reset);
    assert_eq!(m.host.polls.len(), 100);
    assert_eq!(m.host.lines.len(), 100);
    assert!(m.host.lines.iter().all(|l| l == b"get_down"));
    assert_eq!(
        m.changes.operations,
        [Operation::Erase(2), Operation::Program(FLAG, 0)]
    );
    assert_eq!(m.flag(), 0);
}

/// The application must clear its record before the loader asks the host
/// for an image. The loader itself is the sole writer of the flag here.
pub(super) fn silent_recovery(m: &mut Machine, slot: &[u8]) {
    m.stop_at_app = false;
    m.observe_recovery();
    silent_window(m);
    assert_eq!(m.first_poll_record, Some(encoded(0)));
    assert_eq!(record(m), encoded(0));
    m.reboot(true);
    assert_eq!(record(m), encoded(0));
    enter(m, slot);
    restore_stack(m, slot);
    assert_eq!(record(m), encoded(1));
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn three_unhealthy_starts_reopen_the_window() {
    let slot = packed();
    let mut m = Machine::new(stock(), 0, &slot, &[], Host::silent());
    for count in 1..=3 {
        enter(&mut m, &slot);
        restore_stack(&mut m, &slot);
        assert_eq!(record(&m), encoded(count));
        m.reboot(true);
        assert_eq!(record(&m), encoded(count));
    }
    silent_recovery(&mut m, &slot);
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn recovery_installs_an_offered_slot() {
    let slot = packed();
    // Distinguish the offered image by appending an unused transport block.
    let mut offered = slot.clone();
    offered.resize(slot.len() + 128 - slot.len() % 128, 255);
    seal(&mut offered);
    assert_ne!(word(&slot, 0), word(&offered, 0));
    let blocks = offered.len() / 128;
    let mut m = Machine::new(stock(), 0, &slot, &[], Host::offer(offered.clone()));
    set_record(&mut m, encoded(3));
    m.stop_at_app = false;
    assert_eq!(m.run(), Exit::Reset);
    assert!(m.host.done && m.host.crc);
    assert_eq!(
        (m.host.polls.len(), m.host.sent, m.host.resent),
        (1, blocks, 0)
    );
    assert_eq!(m.host.log, [vec![CRC_REQ], vec![ACK; blocks + 1]].concat());
    assert_eq!(record(&m), encoded(0));
    assert_eq!(m.changes.erases, [2, 6, 7, 2]);
    assert_eq!(m.changes.flags(), [255, 0]);
    assert_eq!(m.flag(), 0);
    assert_eq!(
        m.changes.bytes(SECONDARY, BASE + SIZE as u32),
        offered.len()
    );
    assert_eq!(m.changes.bytes(PRIMARY, SECONDARY), 0);
    assert!(m.matches(SECONDARY, &offered));

    m.stop_at_app = true;
    m.reboot(true);
    assert_eq!(record(&m), encoded(0));
    assert_eq!(m.run(), Exit::Entry);
    assert_eq!(m.pc(), word(&offered, 0x204) & !1);
    assert_eq!(m.changes.erases, [3, 4, 5]);
    assert_eq!(m.changes.bytes(PRIMARY, SECONDARY), offered.len());
    assert!(m.matches(PRIMARY, &offered));
    assert_eq!(m.flag(), 0);
}
