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
//! Hostile byte streams against the device parser.
//!
//! A MIIO line is printable ASCII (`0x20..=0x7E`) ended by CR. One LF immediately after
//! that CR is part of the terminator. Any other byte, anywhere, poisons the line until
//! the next CR, including backspace, DEL, a raw LF, and a 512th byte. The poison survives
//! the reply deadline. The assembler below is that rule. It does not call the crate.
//! Replaying the lines it accepts on a clean device must produce the same sets, network
//! tokens, and result lines as the raw stream.

use miio_device::{Device, LINE_MAX, NetState, POLL_MS, Pending, REPLY_MS, Scalar, SetProp, View};
use proptest::prelude::*;

fn device() -> Device {
    Device::new(0, *b"0100")
}

fn sample() -> View {
    View {
        power: false,
        mode: 0,
        preset: 1,
        favorite: 0,
        pm25: Some(12),
        pm25_wide: false,
        humidity: Some(40),
        temp_deci: Some(215),
        fault: 0,
        filter_life: Some(80),
        filter_hours: Some(100),
        child_lock: false,
        brightness: 1,
        buzzer: true,
        motor_rpm: Some(390),
        motor_set_rpm: Some(388),
        door_open: false,
        #[cfg(feature = "product-io")]
        product: miio_device::profile::ProductData::default(),
        ext: miio_device::Ext::default(),
        ext16: miio_device::Ext16::default(),
    }
}

fn pull(device: &mut Device, now: u64, view: &View) -> Vec<u8> {
    let mut out = [0u8; 512];
    let n = device.poll_tx(now, view, &mut out);
    out[..n].to_vec()
}

fn identify(device: &mut Device, view: &View) {
    assert_eq!(pull(device, 0, view), b"model zhimi.airpurifier.mb3\r");
    device.push(1, b"ok\r");
    assert_eq!(pull(device, 1, view), b"ble_config set 1182 0100\r");
    device.push(1, b"ok\r");
    assert_eq!(pull(device, 1, view), b"mcu_version 0100\r");
    device.push(2, b"ok\r");
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Effect {
    Set(Vec<SetProp>),
    Net(NetState),
    Result(Vec<u8>),
}

enum Pump {
    Quiet,
    Down,
}

struct Session {
    dev: Device,
    view: View,
    effects: Vec<Effect>,
    net: Option<NetState>,
}

impl Session {
    fn open() -> Self {
        let mut dev = device();
        let view = sample();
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
        if self.dev.pending() != Pending::Set {
            return;
        }
        let mut props = Vec::new();
        let mut index = 0usize;
        while index < self.dev.set_len() {
            props.push(self.dev.set_prop(index).expect("pending property"));
            index += 1;
        }
        self.effects.push(Effect::Set(props));
        self.dev.settle_set(&[0; 8]);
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

/// Line rules, including the timeout rule the firmware must keep.
///
/// Written from the rule, not from `Device::ingest`: printable bytes accumulate, CR
/// ends the line, one LF after that CR is ignored, and every other byte poisons.
struct Assembler {
    buf: Vec<u8>,
    discard: bool,
    /// The previous byte was CR. The next LF belongs to that terminator.
    after_cr: bool,
}

impl Assembler {
    fn new() -> Self {
        Self {
            buf: Vec::new(),
            discard: false,
            after_cr: false,
        }
    }

    fn timeout(&mut self) {
        if !self.buf.is_empty() {
            self.discard = true;
            self.buf.clear();
        }
    }

    /// `Some` is a complete line that was never poisoned. A poisoned CR yields `None`.
    fn feed(&mut self, byte: u8) -> Option<Vec<u8>> {
        if self.after_cr {
            self.after_cr = false;
            if byte == b'\n' {
                return None;
            }
        }
        if byte == b'\r' {
            let line = if self.discard {
                None
            } else {
                Some(std::mem::take(&mut self.buf))
            };
            self.buf.clear();
            self.discard = false;
            self.after_cr = true;
            return line;
        }
        if self.discard || !(32..=126).contains(&byte) || self.buf.len() == LINE_MAX {
            self.discard = true;
            self.buf.clear();
            return None;
        }
        self.buf.push(byte);
        None
    }
}

struct Spec {
    asm: Assembler,
    deadline: Option<u64>,
    lines: Vec<Vec<u8>>,
}

impl Spec {
    fn new() -> Self {
        Self {
            asm: Assembler::new(),
            deadline: Some(2 + REPLY_MS),
            lines: Vec::new(),
        }
    }

    fn expire(&mut self, now: u64) {
        let Some(deadline) = self.deadline else {
            return;
        };
        if now < deadline {
            return;
        }
        self.asm.timeout();
        self.deadline = None;
    }

    fn note_down(&mut self, pump: &Pump, now: u64) {
        if matches!(pump, Pump::Down) {
            self.deadline = Some(now.saturating_add(REPLY_MS));
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            let Some(line) = self.asm.feed(byte) else {
                continue;
            };
            if self.deadline.take().is_some() {
                self.lines.push(line);
            }
        }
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
    let mut spec = Spec::new();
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

fn split_stream(stream: &[u8], lengths: &[usize], gaps: &[u64]) -> Vec<(u64, Vec<u8>)> {
    let mut out = Vec::new();
    let mut time = 2u64;
    let mut rest = stream;
    let steps = lengths.len().max(gaps.len());
    if steps == 0 {
        return vec![(time, stream.to_vec())];
    }
    for index in 0..steps {
        let gap = gaps.get(index).copied().unwrap_or(0);
        time = time.saturating_add(gap);
        let take = lengths.get(index).copied().unwrap_or(0).min(rest.len());
        let (head, tail) = rest.split_at(take);
        if !head.is_empty() || gap > 0 {
            out.push((time, head.to_vec()));
        }
        rest = tail;
    }
    if !rest.is_empty() {
        time = time.saturating_add(1);
        out.push((time, rest.to_vec()));
    }
    out
}

#[test]
fn discard_persists_across_the_reply_deadline() {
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
fn overflow_discard_survives_reply_deadline() {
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
fn discarded_cr_does_not_drop_the_following_command() {
    let chunks = [(10u64, b"\x00\rdown set_properties 2 2 true\r".to_vec())];
    let (raw, spec) = effects(&chunks);
    assert!(raw.iter().any(|effect| matches!(
        effect,
        Effect::Set(props) if props.first().is_some_and(|prop| {
            prop.siid == 2 && prop.piid == 2 && prop.value == Scalar::Bool(true)
        })
    )));
    assert_eq!(raw, spec);
}

/// Printable ASCII ended by CR is a line. One LF immediately after that CR is the
/// terminator. LF elsewhere, backspace, and DEL poison the line; they are not edits.
#[test]
fn embedded_controls_poison_the_line_instead_of_editing_it() {
    let view = sample();
    let mut dev = device();
    identify(&mut dev, &view);
    assert_eq!(pull(&mut dev, 2, &view), b"get_down\r");

    dev.push(10, b"down set_proper\nties 2 2 true\r");
    assert_ne!(
        dev.pending(),
        Pending::Set,
        "an LF inside the line was deleted and the command ran"
    );

    assert_eq!(pull(&mut dev, 2 + REPLY_MS, &view), b"get_down\r");
    dev.push(1_010, b"down set_properties 2 2 fals\x08e\r");
    assert_ne!(
        dev.pending(),
        Pending::Set,
        "backspace edited the buffer into a command"
    );

    assert_eq!(pull(&mut dev, 2 + 2 * REPLY_MS, &view), b"get_down\r");
    dev.push(2_010, b"down set_properties 2 2 tru\x7fe\r");
    assert_ne!(
        dev.pending(),
        Pending::Set,
        "DEL edited the buffer into a command"
    );

    assert_eq!(pull(&mut dev, 2 + 3 * REPLY_MS, &view), b"get_down\r");
    dev.push(3_010, b"down set_properties 2 2 true\r\n");
    assert_eq!(dev.pending(), Pending::Set);
    assert_eq!(dev.set_prop(0).expect("property").value, Scalar::Bool(true));
    dev.settle_set(&[0]);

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
        Pending::Set,
        "a second LF, after the terminator LF was already used, still started a command"
    );
}

#[test]
fn control_bytes_match_the_line_rule() {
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
fn partial_line_times_out_without_applying_the_tail() {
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
    fn accepted_commands_match_well_formed_lines(
        stream in prop::collection::vec(any::<u8>(), 0..64),
        lengths in prop::collection::vec(0usize..24, 0..8),
        gaps in prop::collection::vec(0u64..4_000, 0..8),
    ) {
        let chunks = split_stream(&stream, &lengths, &gaps);
        let (raw, spec) = effects(&chunks);
        prop_assert_eq!(raw, spec);
    }
}
