//! Which slot runs after reset? Each row covers the final image and
//! the ordered sequence of sector erases, including unsuccessful boots.
use super::{host::Host, image::*, machine::*};
use State::*;
#[derive(Clone, Copy)]
enum State {
    Valid,
    Damaged,
    Empty,
    Unchecked,
    Same,
}
fn primary(state: State) -> Vec<u8> {
    match state {
        Valid => primary_slot(),
        Damaged => corrupt(primary_slot()),
        Empty => vec![],
        Unchecked => {
            let mut b = corrupt(primary_slot());
            put(&mut b, 0, 0);
            b
        }
        Same => unreachable!(),
    }
}
fn pair(boot: &[u8], a: State, b: State, expected: State) {
    let before = primary(a);
    let staging = match b {
        Same => before.clone(),
        Valid => staging_slot(),
        Damaged => corrupt(staging_slot()),
        Empty => vec![],
        Unchecked => {
            let mut data = staging_slot();
            put(&mut data, 0, 0);
            data
        }
    };
    let mut m = Machine::new(boot, 0, &before, &staging, Host::silent());
    let history = m.follow();
    assert!(m.host.wire.is_empty());
    assert_eq!(m.flag(), 0);
    match expected {
        Same => {
            assert_eq!(history, [(Exit::Entry, Changes::default())]);
            assert!(m.matches(PRIMARY, &before));
        }
        Valid => {
            assert_eq!(history.len(), 1);
            let (out, ops) = &history[0];
            assert_eq!(*out, Exit::Entry);
            assert_eq!(ops.erases, [3, 4, 5]);
            assert_eq!(ops.bytes(PRIMARY, SECONDARY), staging_slot().len());
            assert!(m.matches(PRIMARY, &staging_slot()) && m.matches(SECONDARY, &staging_slot()));
        }
        Empty => {
            assert_eq!(history.len(), 2);
            for (out, ops) in history {
                assert_eq!(out, Exit::Reset);
                assert_eq!(ops.erases, [3, 4, 5]);
                assert!(ops.writes.is_empty());
            }
            assert!(m.matches(PRIMARY, &[0xff; 1024]));
        }
        _ => unreachable!(),
    }
}
fn flag(boot: &[u8], value: u8) {
    let mut m = Machine::new(
        boot,
        value,
        &primary_slot(),
        &primary_slot(),
        Host::silent(),
    );
    let history = m.follow();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].0, Exit::Reset);
    assert_eq!(history[0].1.erases, [2]);
    assert_eq!(history[0].1.flags(), [0]);
    assert_eq!(history[1], (Exit::Entry, Changes::default()));
    assert_eq!(m.host.polls.len(), 100);
    assert!(m.matches(PRIMARY, &primary_slot()));
    assert_eq!(m.flag(), 0);
}
fn wear(boot: &[u8]) {
    let mut m = Machine::new(boot, 0, &[], &[], Host::silent());
    for _ in 0..12 {
        assert_eq!(m.run(), Exit::Reset);
        assert_eq!(m.changes.erases, [3, 4, 5]);
        m.reboot(false);
    }
}
fn heal(boot: &[u8]) {
    let mut m = Machine::new(
        boot,
        0,
        &corrupt(primary_slot()),
        &primary_slot(),
        Host::silent(),
    );
    let h = m.follow();
    assert_eq!(
        h.iter()
            .map(|(out, ops)| (*out, ops.erases.clone()))
            .collect::<Vec<_>>(),
        [(Exit::Reset, vec![3, 4, 5]), (Exit::Entry, vec![3, 4, 5])]
    );
    assert!(m.matches(PRIMARY, &primary_slot()));
}
fn length(boot: &[u8], n: usize, ok: bool) {
    let mut data = app(0x33, if ok { n } else { 0x1001 });
    put(&mut data, 4, n as u32);
    let mut m = Machine::new(boot, 0, &data, &data, Host::silent());
    assert_eq!(m.follow().last().unwrap().0 == Exit::Entry, ok);
}
fn unchecked(boot: &[u8], n: u32) {
    let mut data = primary_slot();
    put(&mut data, 0, 0);
    put(&mut data, 4, n);
    let mut m = Machine::new(boot, 0, &data, &[], Host::silent());
    assert_eq!(m.follow(), [(Exit::Entry, Changes::default())]);
}
fn staging(boot: &[u8], n: usize, copy: bool) {
    let other = app(0x22, n);
    let mut m = Machine::new(boot, 0, &primary_slot(), &other, Host::silent());
    assert_eq!(m.run(), Exit::Entry);
    assert!(m.matches(PRIMARY, &if copy { other } else { primary_slot() }));
}
fn oversize(boot: &[u8]) {
    let big = app(0x22, 0x38000);
    let mut m = Machine::new(boot, 0, &primary_slot(), &big, Host::silent());
    m.expect_overlap = true;
    let h = m.follow();
    assert!(!h[0].1.inexact.is_empty());
    assert!(h.len() <= 4 && h.last().unwrap().0 == Exit::Reset);
    assert!(h[0]
        .1
        .writes
        .iter()
        .any(|&(addr, v)| addr >= SECONDARY && v != big[(addr - PRIMARY) as usize]));
    assert!(m.matches(PRIMARY, &[0xff; 1024]) && !m.matches(SECONDARY, &big));
}
fn deterministic(boot: &[u8]) {
    let trace = |fill, chunk| {
        let mut m = Machine::new(
            boot,
            0,
            &corrupt(primary_slot()),
            &staging_slot(),
            Host::silent(),
        );
        m.mcu.mem.ram.fill(fill);
        m.chunk_ms = chunk;
        let exit = m.run();
        (
            exit,
            m.pc(),
            m.bytes(FLAG, SIZE - 0x8000),
            m.changes,
            m.debug,
        )
    };
    let a = trace(0, 100);
    assert!(a == trace(0, 100) && a == trace(0xa5, 100) && a == trace(0, 1));
}
fn handoff(boot: &[u8], original: bool) {
    let mut m = Machine::new(boot, 0, &primary_slot(), &primary_slot(), Host::silent());
    assert_eq!(m.run(), Exit::Entry);
    assert_eq!(m.pc(), ENTRY);
    assert_eq!(m.reg(VTOR), VECTOR);
    assert!(m
        .registers
        .iter()
        .rev()
        .find(|r| r.1 == VTOR)
        .is_some_and(|r| r.2 == VECTOR));
    let sp = m.mcu.cpu.sp();
    assert_ne!(sp, word(&primary_slot(), 0x200));
    let initial = word(boot, 0);
    assert!((initial - 0x40..initial).contains(&sp));
    let lr = m.mcu.cpu.regs.r[14] & !1;
    assert!((BASE..FLAG).contains(&lr));
    assert_eq!(m.mcu.cpu.regs.primask, 0);
    assert_eq!(m.mcu.cpu.ipsr, 0);
    assert_eq!(m.reg(SYSTICK) & 7, 5);
    assert_eq!(m.reg(0xe000_e100), 1 << 15);
    assert_eq!(m.reg(0xe000_e104), (1 << 25) | (1 << 26));
    assert_eq!(m.reg(0xe000_e108), 1 << 6);
    assert_ne!(m.reg(RCC + 0x44) & 16, 0);
    assert_ne!(m.reg(RCC + 0x40) & (1 << 17), 0);
    assert_ne!(m.reg(FLASH + 16) & (1 << 31), 0);
    assert_eq!(m.reg(USART1 + 8), 0x1e6);
    assert_eq!(m.reg(USART2 + 8), 0xf3);
    for uart in [USART1, USART2] {
        assert_ne!(m.reg(uart + 12) & 0x2000, 0)
    }
    assert!(m.host.wire.is_empty() && m.changes.operations.is_empty());
    assert!(m.registers.iter().all(|r| r.1 != 0x4000_3000));
    if original {
        assert_eq!(lr, 0x0800_3e06);
        assert_eq!(m.reg(RCC + 4), 0x2240_0e08);
        assert_eq!(m.reg(RCC + 8) & 3, 2);
        assert_eq!(m.debug.len(), 69);
    } else {
        assert_eq!(m.reg(SYSTICK + 4), 0x3e7f)
    }
}
fn pins(boot: &[u8], flag: u8, high: bool) {
    let mut m = Machine::new(boot, flag, &primary_slot(), &primary_slot(), Host::silent());
    for port in &mut *m.mcu.sys.p.f4.ports.borrow_mut() {
        port.ext_mask = 0xffff;
        port.ext_level = if high { 0xffff } else { 0 };
    }
    if flag != 0 {
        let reads = super::observation::observe_gpio_inputs(&mut m);
        assert_eq!(m.run(), Exit::Reset);
        assert_eq!(reads.get(), 0);
        m.reboot(false);
    }
    let reads = super::observation::observe_gpio_inputs(&mut m);
    assert_eq!(m.run(), Exit::Entry);
    assert_eq!(reads.get(), 0);
    if flag == 0 {
        assert!(m.host.polls.is_empty() && m.changes.operations.is_empty())
    }
}
#[test]
#[ignore = "requires a local 3H flash capture"]
fn original_slots() {
    let mut m = Machine::from_flash(capture(), Host::silent());
    assert_eq!(m.run(), Exit::Entry);
    assert_eq!(m.pc(), word(capture(), 0xc204) & !1);
    assert!(m.changes.operations.is_empty());
}
#[test]
#[ignore = "requires a local 3H flash capture"]
fn original_handoff() {
    handoff(stock(), true)
}
#[test]
fn public_handoff() {
    handoff(standin(), false)
}
both_loaders! {
    flag_one => flag(1);
    flag_low_bits => flag(0x5a);
    flag_high_bit => flag(0x80);
    erased_flag => flag(255);
    zero_flag => pair(Valid, Same, Same);
    valid_identical => pair(Valid, Same, Same);
    valid_replaced => pair(Valid, Valid, Valid);
    valid_bad_staging => pair(Valid, Damaged, Same);
    valid_alone => pair(Valid, Empty, Same);
    valid_zero_checksum => pair(Valid, Unchecked, Same);
    bad_identical => pair(Damaged, Same, Empty);
    bad_replaced => pair(Damaged, Valid, Valid);
    bad_bad_staging => pair(Damaged, Damaged, Empty);
    bad_alone => pair(Damaged, Empty, Empty);
    bad_zero_checksum => pair(Damaged, Unchecked, Empty);
    empty_identical => pair(Empty, Same, Empty);
    empty_replaced => pair(Empty, Valid, Valid);
    empty_bad_staging => pair(Empty, Damaged, Empty);
    empty_alone => pair(Empty, Empty, Empty);
    empty_zero_checksum => pair(Empty, Unchecked, Empty);
    unchecked_identical => pair(Unchecked, Same, Same);
    unchecked_replaced => pair(Unchecked, Valid, Valid);
    unchecked_bad_staging => pair(Unchecked, Damaged, Same);
    unchecked_alone => pair(Unchecked, Empty, Same);
    unchecked_zero_checksum => pair(Unchecked, Unchecked, Same);
    reset_loop_wear => wear();
    self_heal => heal();
    short_primary => length(0xfff, false);
    minimum_primary => length(0x1000, true);
    odd_primary => length(0x1001, true);
    largest_odd_primary => length(0x33fff, true);
    full_primary => length(0x34000, true);
    unchecked_length_zero => unchecked(0);
    unchecked_length_short => unchecked(0xfff);
    unchecked_length_long => unchecked(0x74000);
    unchecked_length_max => unchecked(u32::MAX);
    pins_high => pins(0, true);
    pins_low => pins(0, false);
    pins_window => pins(1, true);
    staging_boundary => staging(0x1000, false);
    staging_minimum => staging(0x1001, true);
    oversize_staging => oversize();
    deterministic_boot => deterministic();
}
