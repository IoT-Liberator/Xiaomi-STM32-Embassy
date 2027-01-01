//! Hostile byte streams against the device parser.
//!
//! A MIIO line is printable ASCII (`0x20..=0x7E`) ended by CR. One LF immediately after
//! that CR is part of the terminator. Any other byte, anywhere, poisons the line until
//! the next CR, including backspace, DEL, a raw LF, and a 512th byte. The poison survives
//! the reply deadline. The shared test module implements that rule. It does not call the crate.
//! Replaying the lines it accepts on a clean device must produce the same sets, network
//! tokens, and result lines as the raw stream.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::unreadable_literal,
    clippy::assert_is_empty,
    unused_must_use
)]

mod common;
#[path = "common/expected_lines.rs"]
mod expected_lines;

use common::{device, identify, pull, view};
use expected_lines::{ExpectedLines, Pump, split_stream};
use miio_device::{
    Device, DeviceState, LINE_MAX, NetState, POLL_MS, PendingRequest, PropertyWrite, REPLY_MS,
    WrittenValue,
};
use proptest::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Effect {
    Set(Vec<PropertyWrite>),
    Net(NetState),
    Result(Vec<u8>),
}

struct Session {
    dev: Device,
    view: DeviceState,
    effects: Vec<Effect>,
    net: Option<NetState>,
}

impl Session {
    fn open() -> Self {
        let mut dev = device();
        let view = view();
        identify(&mut dev, &view);
        assert_eq!(pull(&mut dev, 2, &view), b"get_down\r");
        Self {
            dev,
            view,
            effects: Vec::new(),
            net: None,
        }
    }

    fn pump(&mut self, now: u64) -> Pump {
        loop {
            let tx = pull(&mut self.dev, now, &self.view);
            if tx.is_empty() {
                return Pump::Quiet;
            }
            if tx == b"get_down\r" {
                return Pump::Down;
            }
            if tx.starts_with(b"result ") {
                self.effects.push(Effect::Result(tx));
                self.dev.push(now, b"ok\r");
                continue;
            }
            if tx.starts_with(b"properties_changed ")
                || tx.starts_with(b"model ")
                || tx.starts_with(b"ble_config ")
                || tx.starts_with(b"mcu_version ")
                // Timed queries depend on elapsed time, not the accepted lines.
                // An unrecognized answer leaves network and time unchanged.
                || tx == b"net\r"
                || tx == b"time posix\r"
            {
                self.dev.push(now, b"ok\r");
                continue;
            }
            self.effects.push(Effect::Result(tx));
            return Pump::Quiet;
        }
    }

    fn take_set(&mut self) {
        if self.dev.pending() != PendingRequest::Set {
            return;
        }
        let mut props = Vec::new();
        let mut index = 0usize;
        while index < self.dev.pending_set_len() {
            props.push(self.dev.pending_write(index).expect("pending property"));
            index += 1;
        }
        self.effects.push(Effect::Set(props));
        self.dev.answer_set(&[0; 8]);
    }

    fn take_net(&mut self) {
        let net = self.dev.network();
        if net == self.net {
            return;
        }
        if let Some(state) = net {
            self.effects.push(Effect::Net(state));
        }
        self.net = net;
    }

    fn push(&mut self, now: u64, bytes: &[u8]) {
        self.dev.push(now, bytes);
        self.take_set();
        self.take_net();
    }
}

fn replay(lines: &[Vec<u8>]) -> Vec<Effect> {
    let mut session = Session::open();
    let mut now = 2u64;
    for line in lines {
        let mut spins = 0u8;
        now = now.saturating_add(REPLY_MS);
        loop {
            match session.pump(now) {
                Pump::Down => break,
                Pump::Quiet => {
                    spins = spins.saturating_add(1);
                    if spins > 8 {
                        break;
                    }
                    now = now.saturating_add(REPLY_MS);
                }
            }
        }
        now = now.saturating_add(1);
        let mut framed = line.clone();
        framed.push(b'\r');
        session.push(now, &framed);
        now = now.saturating_add(1);
        let _ = session.pump(now);
    }
    session.effects
}

fn effects(chunks: &[(u64, Vec<u8>)]) -> (Vec<Effect>, Vec<Effect>) {
    let mut session = Session::open();
    let mut spec = ExpectedLines::new();
    for (now, bytes) in chunks {
        spec.expire(*now);
        let pump = session.pump(*now);
        spec.note_down(&pump, *now);
        spec.push(bytes);
        session.push(*now, bytes);
        let pump = session.pump(*now);
        spec.note_down(&pump, *now);
    }
    let spec_effects = replay(&spec.lines);
    (session.effects, spec_effects)
}

fn assert_same(chunks: &[(u64, Vec<u8>)]) {
    let (raw, spec) = effects(chunks);
    assert_eq!(raw, spec);
}

#[test]
fn a_spoiled_line_stays_spoiled_after_the_reply_deadline() {
    let chunks = [
        (10u64, vec![0]),
        (1002, b"down set_properties 2 2 true\r".to_vec()),
    ];
    let (raw, spec) = effects(&chunks);
    assert!(
        raw.iter().all(|effect| !matches!(effect, Effect::Set(_))),
        "a line that started with NUL was applied: {raw:?}"
    );
    assert_eq!(raw, spec);
}

#[test]
fn an_overlong_line_stays_spoiled_after_the_reply_deadline() {
    let mut burst = vec![b'A'; LINE_MAX];
    burst.push(b'B');
    let chunks = [
        (10u64, burst),
        (1002, b"down set_properties 2 2 true\r".to_vec()),
    ];
    let (raw, spec) = effects(&chunks);
    assert!(
        raw.iter().all(|effect| !matches!(effect, Effect::Set(_))),
        "an overflowed line was applied: {raw:?}"
    );
    assert_eq!(raw, spec);
}

#[test]
fn the_command_after_a_spoiled_line_is_taken() {
    let chunks = [(10u64, b"\x00\rdown set_properties 2 2 true\r".to_vec())];
    let (raw, spec) = effects(&chunks);
    assert!(raw.iter().any(|effect| matches!(
        effect,
        Effect::Set(props) if props.first().is_some_and(|prop| {
            prop.siid == 2 && prop.piid == 2 && prop.value == WrittenValue::Bool(true)
        })
    )));
    assert_eq!(raw, spec);
}

/// Printable ASCII ended by CR is a line. One LF immediately after that CR is the
/// terminator. LF elsewhere, backspace, and DEL poison the line; they are not edits.
#[test]
fn a_control_byte_spoils_the_line_instead_of_editing_it() {
    let view = view();
    let mut dev = device();
    identify(&mut dev, &view);
    assert_eq!(pull(&mut dev, 2, &view), b"get_down\r");

    dev.push(10, b"down set_proper\nties 2 2 true\r");
    assert_ne!(
        dev.pending(),
        PendingRequest::Set,
        "an LF inside the line was deleted and the command ran"
    );

    assert_eq!(pull(&mut dev, 2 + REPLY_MS, &view), b"get_down\r");
    dev.push(1_010, b"down set_properties 2 2 fals\x08e\r");
    assert_ne!(
        dev.pending(),
        PendingRequest::Set,
        "backspace edited the buffer into a command"
    );

    assert_eq!(pull(&mut dev, 2 + 2 * REPLY_MS, &view), b"get_down\r");
    dev.push(2_010, b"down set_properties 2 2 tru\x7fe\r");
    assert_ne!(
        dev.pending(),
        PendingRequest::Set,
        "DEL edited the buffer into a command"
    );

    assert_eq!(pull(&mut dev, 2 + 3 * REPLY_MS, &view), b"get_down\r");
    dev.push(3_010, b"down set_properties 2 2 true\r\n");
    assert_eq!(dev.pending(), PendingRequest::Set);
    assert_eq!(
        dev.pending_write(0).expect("property").value,
        WrittenValue::Bool(true)
    );
    dev.answer_set(&[0]);

    let mut now = 3_010u64;
    let mut saw_down = false;
    for _ in 0..8 {
        let tx = pull(&mut dev, now, &view);
        if tx == b"get_down\r" {
            saw_down = true;
            break;
        }
        if tx.is_empty() {
            now = now.saturating_add(POLL_MS);
            continue;
        }
        // The one LF after this CR is already consumed, so a later LF is not a terminator.
        dev.push(now, b"ok\r\n");
        now = now.saturating_add(1);
    }
    assert!(saw_down, "the following LF must arrive during get_down");
    dev.push(now, b"\ndown set_properties 2 2 false\r");
    assert_ne!(
        dev.pending(),
        PendingRequest::Set,
        "a second LF, after the terminator LF was already used, still started a command"
    );
}

#[test]
fn lines_with_control_bytes_give_what_the_line_rule_says() {
    assert_same(&[(10, b"down set_proper\nties 2 2 true\r".to_vec())]);
    assert_same(&[(10, b"down set_properties 2 2 fals\x08e\r".to_vec())]);
    assert_same(&[(10, b"down set_properties 2 2 tru\x7fe\r".to_vec())]);
    assert_same(&[(10, b"down set_properties 2 2 true\r\n".to_vec())]);
    assert_same(&[(
        10,
        b"down set_properties 2 2 true\r\n\ndown set_properties 7 1 true\r".to_vec(),
    )]);
}

#[test]
fn the_end_of_a_line_that_timed_out_is_not_applied() {
    let chunks = [
        (10u64, b"down set_properties 2 2 true".to_vec()),
        (1002, b"\r".to_vec()),
    ];
    assert_same(&chunks);
    let (raw, _) = effects(&chunks);
    assert!(raw.iter().all(|effect| !matches!(effect, Effect::Set(_))));
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::with_cases(64) })]
    #[test]
    fn any_byte_stream_yields_only_its_well_formed_lines(
        stream in prop::collection::vec(any::<u8>(), 0..64),
        lengths in prop::collection::vec(0usize..24, 0..8),
        gaps in prop::collection::vec(0u64..4_000, 0..8),
    ) {
        let chunks = split_stream(&stream, &lengths, &gaps);
        let (raw, spec) = effects(&chunks);
        prop_assert_eq!(raw, spec);
    }
}

#[test]
fn the_command_is_invisible_before_cr_and_a_bad_suffix_discards_the_whole_batch() {
    let mut full = b"down set_properties 2 2 true 2 3 false".to_vec();
    full.resize(511, b' ');
    for chunk in [1, 16, 32, 127, 128, 511] {
        for suffix in [b"\r".as_slice(), b"X\r", b"\0\r"] {
            let mut session = Session::open();
            let d = &mut session.dev;
            for batch in full.chunks(chunk) {
                d.push(4, batch);
                assert_ne!(d.pending(), PendingRequest::Set);
            }
            d.push(50, suffix);
            if suffix == b"\r" {
                assert_eq!(d.pending_set_len(), 2);
            } else {
                assert_ne!(d.pending(), PendingRequest::Set);
                d.push(52, b"down set_properties 2 2 false\r");
                assert_eq!(d.pending_set_len(), 1);
                assert_eq!(d.pending_write(0).unwrap().value, WrittenValue::Bool(false));
            }
        }
    }
}
