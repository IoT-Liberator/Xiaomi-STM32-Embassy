//! MIIO offers, XMODEM recovery and the persistent update flag.
//! Each exchange runs against the actual receiver in the chosen image.
use super::{host::*, image::*, machine::*};
use Fault::*;

fn window(boot: &[u8], original: bool) {
    let mut m = Machine::new(boot, 1, &primary_slot(), &primary_slot(), Host::silent());
    if !original {
        m.mcu.sys.p.f4.uart_instant_tx.set(1 << 1);
    }
    assert_eq!(m.run(), Exit::Reset);
    assert_eq!(m.host.polls.len(), 100);
    assert!(m.host.lines.iter().all(|l| l == b"get_down"));
    let intervals: std::collections::BTreeSet<_> =
        m.host.polls.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(intervals.iter().all(|v| if original {
        (130..=150).contains(v)
    } else {
        *v == 205
    }));
    assert_eq!(m.changes.erases, [2]);
    assert_eq!(m.changes.flags(), [0]);
}
#[test]
#[ignore = "requires a local 3H flash capture"]
fn original_window() {
    window(stock(), true)
}
#[test]
fn public_window() {
    window(standin(), false)
}

fn reply(boot: &[u8], line: &[u8], accepted: bool) {
    let mut host = Host::reply(line);
    if accepted {
        host.image = staging_slot()
    }
    let mut m = Machine::new(boot, 1, &primary_slot(), &primary_slot(), host);
    let history = m.follow();
    assert_eq!(history.last().unwrap().0, Exit::Entry);
    if accepted {
        assert!(
            m.host.lines[0] == b"get_down"
                && m.host.lines[1].starts_with(b"result ")
                && m.host.lines[1].len() == 14
        );
        assert!(m.host.done && m.matches(PRIMARY, &staging_slot()));
    } else {
        assert_eq!(m.host.polls.len(), 100);
        assert!(m.matches(PRIMARY, &primary_slot()));
        assert!(history
            .iter()
            .all(|(_, ops)| ops.erases.iter().all(|s| *s != 6 && *s != 7)));
    }
}
fn install(boot: &[u8], primary: &[u8]) {
    let mut m = Machine::new(boot, 1, primary, primary, Host::offer(staging_slot()));
    let h = m.follow();
    assert_eq!(h.len(), 2);
    let (a, recv) = &h[0];
    let (b, copy) = &h[1];
    assert!(m.host.done && m.host.crc);
    assert_eq!(m.host.log, [vec![CRC_REQ], vec![ACK; 97]].concat());
    assert_eq!((*a, *b), (Exit::Reset, Exit::Entry));
    assert_eq!(recv.erases, [2, 6, 7, 2]);
    assert_eq!(recv.flags(), [255, 0]);
    assert_eq!(
        recv.bytes(SECONDARY, BASE + SIZE as u32),
        staging_slot().len()
    );
    assert_eq!(recv.bytes(PRIMARY, SECONDARY), 0);
    assert_eq!(copy.erases, [3, 4, 5]);
    assert_eq!(copy.bytes(PRIMARY, SECONDARY), staging_slot().len());
    assert!(m.matches(PRIMARY, &staging_slot()) && m.matches(SECONDARY, &staging_slot()));
    assert_eq!((m.flag(), m.pc()), (0, ENTRY));
}

#[test]
fn final_ack_precedes_reset() {
    // Step faster than a UART frame. A queued byte alone is insufficient
    // when the simulated processor requests a reset.
    let mut m = Machine::new(
        standin(),
        1,
        &primary_slot(),
        &[],
        Host::offer(staging_slot()),
    );
    const STEP_NS: u64 = 10_000;
    assert_eq!(m.run_with_quantum(90_000, STEP_NS), Exit::Reset);
    assert_eq!(m.flag(), 0);
    assert!(m.matches(SECONDARY, &staging_slot()));
    assert!(
        m.host.done,
        "sender did not receive the EOT acknowledgement"
    );
    const TRANSMISSION_COMPLETE: u32 = 1 << 6;
    assert_ne!(m.reg(USART1) & TRANSMISSION_COMPLETE, 0);
}

fn no_flag(boot: &[u8]) {
    for (primary, exit) in [(primary_slot(), Exit::Entry), (vec![], Exit::Reset)] {
        let mut m = Machine::new(boot, 0, &primary, &[], Host::offer(staging_slot()));
        assert_eq!(m.follow().last().unwrap().0, exit);
        assert!(m.host.wire.is_empty());
    }
}
fn checksum(boot: &[u8]) {
    let mut h = Host::offer(staging_slot());
    h.checksum = true;
    let mut m = Machine::new(boot, 1, &primary_slot(), &primary_slot(), h);
    m.follow();
    assert!(!m.host.crc && m.host.done);
    assert_eq!(
        m.host.log,
        [vec![CRC_REQ; 32], vec![NAK], vec![ACK; 97]].concat()
    );
    assert!(m.matches(PRIMARY, &staging_slot()));
}
fn wrap(boot: &[u8]) {
    let data = app(0x22, 0x9000);
    let mut m = Machine::new(
        boot,
        1,
        &primary_slot(),
        &primary_slot(),
        Host::offer(data.clone()),
    );
    assert_eq!(m.follow().last().unwrap().0, Exit::Entry);
    assert_eq!((m.host.sent, m.host.resent, m.host.done), (288, 0, true));
    assert!(m.matches(PRIMARY, &data) && m.matches(SECONDARY, &data));
}
fn retry(boot: &[u8], fault: Fault, nak: usize, ack: usize) {
    let mut m = Machine::new(
        boot,
        1,
        &primary_slot(),
        &primary_slot(),
        Host::offer(staging_slot()).with(fault),
    );
    assert_eq!(m.follow().last().unwrap().0, Exit::Entry);
    assert_eq!(
        (m.host.count(NAK), m.host.count(ACK), m.host.done),
        (nak, ack, true)
    );
    assert!(m.matches(PRIMARY, &staging_slot()) && m.matches(SECONDARY, &staging_slot()));
}
fn missing(boot: &[u8]) {
    let mut m = Machine::new(
        boot,
        1,
        &primary_slot(),
        &primary_slot(),
        Host::offer(staging_slot()).with(Skip),
    );
    assert_eq!(m.run_for(60_000), Exit::Limit);
    assert_eq!(m.host.count(ACK), 5);
    assert!(m.host.count(NAK) > 40 && m.host.count(CAN) == 0);
    assert_eq!(m.changes.bytes(SECONDARY, BASE + SIZE as u32), 640);
    assert_eq!(m.flag(), 255);
    m.check();
}
fn stalled(boot: &[u8]) {
    let mut m = Machine::new(
        boot,
        1,
        &primary_slot(),
        &primary_slot(),
        Host::offer(staging_slot()).with(Stall),
    );
    let h = m.follow();
    assert_eq!(
        m.host.log,
        [
            vec![CRC_REQ],
            vec![ACK; 5],
            vec![CAN; 3],
            b"get_down\r".repeat(99)
        ]
        .concat()
    );
    assert_eq!(h[0].1.flags(), [255, 0]);
    assert_eq!(h[1], (Exit::Entry, Changes::default()));
    assert!(m.matches(PRIMARY, &primary_slot()));
}
fn cancelled(boot: &[u8]) {
    let mut m = Machine::new(
        boot,
        1,
        &primary_slot(),
        &primary_slot(),
        Host::offer(staging_slot()).with(Cancel),
    );
    assert_eq!(m.follow().last().unwrap().0, Exit::Entry);
    assert_eq!(&m.host.log[..7], [CRC_REQ, ACK, ACK, ACK, ACK, ACK, ACK]);
    assert!(m.matches(PRIMARY, &primary_slot()));
}
fn incomplete(boot: &[u8]) {
    let mut h = Host::offer(staging_slot());
    h.no_eot = true;
    let mut m = Machine::new(boot, 1, &primary_slot(), &primary_slot(), h);
    assert_eq!(m.follow().last().unwrap().0, Exit::Entry);
    assert_eq!((m.host.done, m.host.count(CAN)), (false, 3));
    assert!(m.matches(PRIMARY, &staging_slot()));
}
fn empty(boot: &[u8]) {
    let mut m = Machine::new(
        boot,
        1,
        &primary_slot(),
        &primary_slot(),
        Host::offer(vec![]),
    );
    let h = m.follow();
    assert_eq!(h[0].1.erases, [2, 6, 7, 2]);
    assert_eq!(h.last().unwrap().0, Exit::Entry);
    assert!(m.matches(PRIMARY, &primary_slot()) && m.matches(SECONDARY, &[255; 1024]));
}
pub fn two_offers() -> Host {
    let mut h = Host::offer(staging_slot()).with(Cancel);
    h.then = Some(Box::new(Host::offer(update_slot())));
    h
}
fn second(boot: &[u8]) {
    let mut m = Machine::new(boot, 1, &primary_slot(), &primary_slot(), two_offers());
    assert_eq!(m.run(), Exit::Reset);
    assert!(m.host.then.as_ref().unwrap().done);
    let writes: Vec<_> = m
        .changes
        .writes
        .iter()
        .filter(|(a, _)| *a >= SECONDARY)
        .skip(640)
        .collect();
    assert_eq!(writes.len(), update_slot().len());
    assert_eq!(writes[0].0, SECONDARY + 640);
    assert!(!m.matches(SECONDARY, &update_slot()));
    m.reboot(false);
    assert_eq!(m.follow().last().unwrap().0, Exit::Entry);
    assert!(m.matches(PRIMARY, &primary_slot()));
    m.mcu.load(&[1], FLAG);
    m.host = Host::offer(update_slot());
    m.reboot(false);
    assert_eq!(m.follow().last().unwrap().0, Exit::Entry);
    assert!(m.matches(PRIMARY, &update_slot()));
}
fn long_block(boot: &[u8], captured: bool) {
    let mut h = Host::offer(staging_slot());
    h.block = 1024;
    let mut m = Machine::new(boot, 1, &primary_slot(), &primary_slot(), h);
    // The captured receiver reaches reserved USART1 offsets on an STX packet.
    // Keep this register model confined to that image and that packet size.
    let reserved = captured.then(|| super::observation::observe_reserved_uart(&mut m));
    assert_eq!(m.run_for(36_000), Exit::Limit);
    if let Some(uart) = reserved {
        uart.assert_exercised();
    }
    assert_eq!(m.host.log, [CRC_REQ]);
    assert_eq!(m.changes.bytes(SECONDARY, BASE + SIZE as u32), 0);
    assert_eq!(m.flag(), 255);
    m.check();
    m.host = Host::silent();
    m.reboot(false);
    assert_eq!(m.follow().last().unwrap().0, Exit::Entry);
    assert_eq!(m.host.polls.len(), 100);
    assert!(m.matches(PRIMARY, &primary_slot()));
}
fn repeating(boot: &[u8]) {
    let mut m = Machine::new(
        boot,
        1,
        &primary_slot(),
        &primary_slot(),
        Host::offer(staging_slot()).with(Repeat),
    );
    m.run_for(12_000);
    assert!(m.host.cancelled() && m.host.count(CAN) >= 1);
    assert_eq!((m.host.count(ACK), m.host.repeats), (30, 26));
    assert_eq!(m.changes.bytes(SECONDARY, BASE + SIZE as u32), 768);
    m.check();
}
fn schedule(boot: &[u8]) {
    let run = |ms| {
        let mut m = Machine::new(
            boot,
            1,
            &primary_slot(),
            &primary_slot(),
            Host::offer(staging_slot()),
        );
        m.chunk_ms = ms;
        (m.run(), m.changes)
    };
    assert!(run(1) == run(50));
}
fn returns(boot: &[u8], restore: bool) {
    let mut data = app(0x55, 0x2000);
    // Synthetic reset entry. The second version also restores VTOR and TICKINT.
    let code: &[u16] = if restore {
        put(&mut data, 0x220, VTOR);
        put(&mut data, 0x224, BASE);
        put(&mut data, 0x228, SYSTICK);
        &[
            0x4805, 0x4906, 0x6001, 0x4806, 0x6801, 0x2202, 0x4311, 0x6001, 0x4770,
        ]
    } else {
        &[0x4770]
    };
    for (i, w) in code.iter().enumerate() {
        data[0x208 + i * 2..0x20a + i * 2].copy_from_slice(&w.to_le_bytes())
    }
    seal(&mut data);
    let mut m = Machine::new(boot, 0, &data, &data, Host::offer(staging_slot()));
    m.stop_at_app = false;
    if !restore {
        assert_eq!(m.run_for(2000), Exit::Limit);
        assert_eq!((m.host.polls.len(), m.host.lines.len()), (1, 1));
        assert!(m.changes.operations.is_empty());
        assert_eq!(m.reg(SYSTICK) & 2, 0);
        m.check();
        return;
    }
    assert_eq!(m.run(), Exit::Reset);
    assert!(m.host.done && m.matches(SECONDARY, &staging_slot()));
    assert_eq!(m.changes.erases, [2, 6, 7, 2]);
    assert_eq!(m.flag(), 0);
    m.stop_at_app = true;
    m.reboot(false);
    assert_eq!(m.run(), Exit::Entry);
    assert!(m.matches(PRIMARY, &staging_slot()));
    let mut m = Machine::new(boot, 0, &data, &data, Host::silent());
    m.stop_at_app = false;
    assert_eq!(m.run(), Exit::Reset);
    assert_eq!(m.host.polls.len(), 100);
    assert_eq!(m.changes.flags(), [0]);
}

both_loaders! {
    none => reply(b"down none\r", false);
    ok => reply(b"ok\r", false);
    keyword_only => reply(b"update_fw\r", false);
    misspelling => reply(b"down update_fx\r", false);
    error => reply(b"error\r", false);
    offer => reply(OFFER, true);
    no_terminator => reply(b"down update_fw", true);
    extra_words => reply(b"down  update_fw extra\r", true);
    keyword_prefix => reply(b"zz update_fwq", true);
    crc_transfer => install(&primary_slot());
    erased_primary => install(&[]);
    no_flag_no_update => no_flag();
    checksum_fallback => checksum();
    sequence_wrap => wrap();
    bad_check => retry(Corrupt, 1, 97);
    complement => retry(Complement, 1, 97);
    duplicate => retry(Duplicate, 0, 98);
    skipped_block => missing();
    stalled_sender => stalled();
    cancellation => cancelled();
    missing_eot => incomplete();
    empty_transfer => empty();
    second_offer => second();
    long_packet => long_block(CAPTURED);
    repeat_budget => repeating();
    scheduler_independence => schedule();
    return_without_clock => returns(false);
    return_with_clock => returns(true);
}
#[test]
#[ignore = "requires a local 3H flash capture"]
fn original_update_entry() {
    let mut m = Machine::from_flash(capture(), Host::silent());
    m.stop_at_app = false;
    m.mcu.cpu.regs.r[15] = 0x0801_99f7;
    m.cut = Some(2);
    assert_eq!(m.run(), Exit::Cut);
    assert_eq!(
        m.changes.operations,
        [Operation::Erase(2), Operation::Program(FLAG, 1)]
    );
}
