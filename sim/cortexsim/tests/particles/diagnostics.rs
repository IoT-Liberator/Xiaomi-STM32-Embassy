//! Exercise service 91 over the firmware's actual MIIO UART. No LAN or
//! cloud provenance is available on this link. Passive capture stays
//! available and every operation that can perturb the sensor is rejected.
use crate::{
    dialogue::Appliance,
    harness::unit::{MiioLink, Setup, Unit},
    oled,
    particle_uart::{checksum, measurement, reply, Stack, DIALOGUE, SERIAL_DATA, VERSION, WAKE},
};

const RECEIVING: u8 = 2;
const COMPLETE: u8 = 3;
const TIMEOUT: u8 = 4;
const OVERFLOW: u8 = 5;
const FAILED: u8 = 6;

pub(super) fn get(u: &mut Unit, piid: u32) -> Vec<u8> {
    hex_bytes(&u.get(91, piid))
}

pub(super) fn hex_bytes(value: &str) -> Vec<u8> {
    let text = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .expect("quoted service 91 value");
    assert!(text.len() <= 120 && text.len().is_multiple_of(2));
    (0..text.len())
        .step_by(2)
        .map(|p| u8::from_str_radix(&text[p..p + 2], 16).expect("hex reply"))
        .collect()
}
pub(super) fn word(data: &[u8], start: usize) -> u32 {
    u32::from_le_bytes(data[start..start + 4].try_into().unwrap())
}
fn set(u: &mut Unit, piid: u32, id: u32, data: &[u8]) -> i64 {
    let hex: String = id
        .to_le_bytes()
        .iter()
        .chain(data)
        .map(|x| format!("{x:02X}"))
        .collect();
    u.set(91, piid, &format!("\"{hex}\""))
}
pub(super) fn capture(u: &mut Unit, id: u32, ms: u16) {
    let [lo, hi] = ms.to_le_bytes();
    let queued = u.now_ms();
    let first = u.host().sent.len();
    assert_eq!(set(u, 43, id, &[0, lo, hi]), 0);
    // The host samples replies every 20 ms. Separate radio polling delay
    // from the interval between sending the SET and seeing its reply.
    let sent = u.host().sent[first..]
        .iter()
        .find(|(_, line)| line.starts_with("down set_properties 91 43 "))
        .expect("capture request was not delivered")
        .0;
    let acknowledged = u.host().results.last().unwrap().0;
    eprintln!(
        "Particle capture SET: {} poll_wait_ms={} reply_ms={}",
        u.id,
        sent - queued,
        acknowledged - sent,
    );
}
pub(super) fn status(u: &mut Unit, id: u32, phase: u8) -> Vec<u8> {
    let state = get(u, 41);
    assert_eq!(state.len(), 23);
    assert_eq!(word(&state, 0), id);
    assert_eq!(state[4], phase);
    state
}

/// GET never advances a cursor. Treat changes of operation, position,
/// advertised length or terminal offset as stale or mixed fragments.
fn records(u: &mut Unit, id: u32, end: u32) -> [Vec<u8>; 3] {
    let mut bytes = Vec::new();
    while bytes.len() < end as usize {
        let at = bytes.len() as u32;
        let mut select = vec![0];
        select.extend(at.to_le_bytes());
        assert_eq!(set(u, 45, id, &select), 0);
        let chunk = get(u, 44);
        assert_eq!(word(&chunk, 0), id);
        assert_eq!(word(&chunk, 4), at);
        assert_eq!(word(&chunk, 8), end);
        let len = (end - at).min(46) as usize;
        assert_eq!(usize::from(chunk[12]), len);
        assert_eq!(chunk.len(), 14 + len);
        assert_eq!(chunk[13], if at + (len as u32) < end { 2 } else { 0 });
        if at == 0 {
            assert_eq!(get(u, 44), chunk, "GET advanced the cursor");
        }
        bytes.extend_from_slice(&chunk[14..]);
    }
    let mut stream = [vec![], vec![], vec![]];
    let mut pending = &bytes[..];
    let mut last = 0;
    while !pending.is_empty() {
        let time = word(pending, 1);
        assert!(time >= last, "capture timestamps moved backwards");
        last = time;
        let n = usize::from(pending[5]);
        assert!(n > 0);
        stream[usize::from(pending[0])].extend_from_slice(&pending[6..6 + n]);
        pending = &pending[6 + n..];
    }
    stream
}

pub fn passive_capture_preserves_every_byte() {
    let mut u = Unit::silent(Setup::default());
    let stack = {
        let b = &mut u.board.b;
        let start = b.elf.symbol("_stack_end").unwrap();
        let top = b.elf.symbol("_stack_start").unwrap();
        Stack::mark(&mut b.mcu, start, top)
    };
    let mut s = oled::start(&mut u);
    let caps: u32 = s.board.get(91, 2).parse().unwrap();
    assert_eq!(caps & 128, 128);
    let features = get(s.board, 40);
    assert_eq!(
        features,
        [
            1,
            if s.pulse_ms.is_some() { 5 } else { 1 },
            41,
            46,
            0,
            16,
            0,
            0,
            0,
            0
        ]
    );
    status(s.board, 0, 0);
    assert_eq!(get(s.board, 42)[0], 0);
    let id = 0x1234;
    capture(s.board, id, 3000);
    let initial = status(s.board, id, RECEIVING);
    s.board.run(300);
    capture(s.board, id, 3000);
    let before = status(s.board, id, RECEIVING);
    assert!(
        word(&before, 19) + 300 <= word(&initial, 19),
        "duplicate extended recording"
    );
    let mut raw = measurement(0x44, 0x9a, 20);
    raw[8..10].copy_from_slice(&80u16.to_be_bytes());
    raw[10..12].copy_from_slice(&8u16.to_be_bytes());
    raw[29] = 1;
    checksum(&mut raw);
    let mut bad = raw;
    bad[31] ^= 1;
    let long = reply(11, &[0x35; 52]);
    let short = reply(11, &[7]);
    assert_eq!(long.len(), 56);
    assert_eq!(short, [0x16, 2, 11, 7, 0xd6]);
    let broken = &[0x42, 0x4d, 0, 27, 0, 0, 0];
    let bytes = [broken.as_slice(), &long, &raw, &short, &bad, &raw[..15]].concat();
    s.send(&bytes);
    assert_eq!(s.board.get(91, 11), "80");
    assert_eq!(s.board.get(91, 15), "39");
    let frame = get(s.board, 42);
    assert_eq!(frame.len(), 41);
    assert_eq!(frame[0], 1);
    assert_eq!(word(&frame, 1), 1);
    assert_eq!(&frame[9..], raw);
    let stats = get(s.board, 46);
    assert_eq!(word(&stats, 0), 1);
    for counter in [4, 8, 12] {
        assert!(word(&stats, counter) > 0);
    }
    s.board.run(3100);
    let done = status(s.board, id, COMPLETE);
    assert_eq!(done[6], 6);
    assert_eq!(word(&done, 15), 0);
    let [rx, tx, events] = records(s.board, id, word(&done, 11));
    assert_eq!(rx, bytes);
    assert!(tx.is_empty() && events.is_empty());
    // A LAN retry arriving after completion must not start a new window.
    capture(s.board, id, 3000);
    assert_eq!(status(s.board, id, COMPLETE), done);
    assert_eq!(
        get(s.board, 42),
        frame,
        "reads refreshed the acquired frame"
    );
    assert!(word(&get(s.board, 46), 28) > word(&stats, 28));
    assert!(s.peer.sent().is_empty());
    assert!(s.board.running());
    let id = s.board.id;
    stack.report(id, &s.board.board.b.mcu);
}

pub fn radio_cannot_grant_transmit_authority() {
    let mut u = Unit::silent(Setup::default());
    let s = oled::start(&mut u);
    for cmd in [
        VERSION,
        &[0x11, 2, 11, 7, 0xdb],
        &[0x11, 2, 11, 1, 0xe1],
        WAKE,
        &[0xab; 41],
    ] {
        let data = [&[1, 0xdc, 5][..], cmd].concat();
        for _ in 0..2 {
            assert_eq!(set(s.board, 43, 17, &data), -4005);
        }
    }
    for op in 2..=6 {
        assert_eq!(set(s.board, 43, 18, &[op, 0, 0]), -4005);
    }
    status(s.board, 0, 0);
    assert!(s.peer.sent().is_empty());
    assert!(s.peer.transitions_ps().is_empty());
    capture(s.board, 19, 250);
    s.board.run(500);
    status(s.board, 19, TIMEOUT);
    capture(s.board, 20, 60000);
    assert_eq!(set(s.board, 45, 19, &[0, 0, 0, 0, 0]), -4005);
    assert_eq!(set(s.board, 43, 19, &[0, 1, 0]), -4005);
    assert_eq!(set(s.board, 43, 20, &[0, 1, 0]), -4005);
    assert_eq!(set(s.board, 45, 20, &[1, 0, 0, 0, 0]), 0);
    status(s.board, 20, FAILED);
    assert!(s.peer.sent().is_empty());
}

pub fn capture_observes_identification_and_hot_swap() {
    let mut u = Unit::silent(Setup::default());
    let mut s = oled::start(&mut u);
    capture(s.board, 1, 2500);
    let frame = measurement(0x43, 0x80, 300);
    s.send(&frame);
    s.answer(115);
    s.send(&frame);
    assert_eq!(s.board.pm(), "260");
    let replacement = measurement(0x44, 0x82, 90);
    for _ in 0..3 {
        s.send(&replacement);
    }
    assert_eq!(s.board.get(91, 13), "-4004");
    assert_eq!(s.board.pm(), "90");
    s.board.run(2600);
    let state = status(s.board, 1, COMPLETE);
    assert_eq!(state[6], 7);
    let [rx, tx, _] = records(s.board, 1, word(&state, 11));
    assert_eq!(tx, DIALOGUE.concat());
    let mut expected = frame.to_vec();
    expected.extend(reply(0x1e, b"PM V3.01.1.01"));
    expected.extend(reply(0x1f, SERIAL_DATA));
    expected.extend(reply(7, &[115]));
    expected.extend(frame);
    expected.extend(replacement.repeat(3));
    assert_eq!(rx, expected);
    assert_eq!(s.peer.sent(), tx);
    let last_fragment = get(s.board, 44);
    capture(s.board, 2, 1000);
    let empty = get(s.board, 44);
    assert_eq!(word(&empty, 0), 2);
    assert_eq!(word(&empty, 8), 0);
    assert_eq!(empty.len(), 14);
    assert_ne!(last_fragment, empty);
    assert_eq!(
        word(&last_fragment, 0),
        1,
        "old operation must remain distinguishable"
    );
}

pub fn unattended_overflow_preserves_the_interlock() {
    let mut u = Unit::silent(Setup::default());
    let mut s = oled::start(&mut u);
    capture(s.board, 123, 6000);
    // An unattended client stops reading. Fill the ring and keep the
    // motor supervised while the particle UART remains busy at 9600.
    s.board.host().silent = true;
    s.send(&vec![0xab; 4600]);
    assert!(s.board.running());
    s.board.run(1100);
    s.board.host().silent = false;
    let state = status(s.board, 123, OVERFLOW);
    assert!(word(&state, 7) > 0);
    assert_eq!(word(&state, 7), word(&state, 15));
    let chunk = get(s.board, 44);
    assert_eq!(word(&chunk, 4), word(&state, 7));
    assert_eq!(chunk[13] & 1, 1);
    let stats = get(s.board, 46);
    assert_eq!(word(&stats, 20), word(&state, 15));
    assert!(word(&stats, 24) > 0);
    capture(s.board, 124, 60000);
    s.peer.send(s.board.now_ps(), &[0xaa; 256]);
    s.board.run(20);
    s.board.trip();
    assert!(!s.board.running());
    assert_eq!(s.board.resets(), 0);
}
