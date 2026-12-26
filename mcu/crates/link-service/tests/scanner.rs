#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::unreadable_literal
)]
//! The MIIO line rule through [`Front`].
//!
//! A line is printable ASCII (`0x20..=0x7E`) ended by CR. One LF immediately after that
//! CR is part of the terminator. Any other byte poisons the line until the next CR.
//! The scanner here is that rule. It does not call the device. Replaying the lines it
//! accepts must leave the same settings as feeding the raw bytes.

use link_service::{Front, FwVersion, Identity, LINE_OUT, Snapshot};
use miio_device::{LINE_MAX, POLL_MS, REPLY_MS};
use proptest::prelude::*;
use purifier_core::{Controller, Mode, Settings};

fn fw() -> FwVersion {
    FwVersion {
        major: 0,
        minor: 1,
        patch: 0,
        build: 0,
    }
}

fn ctl() -> Controller {
    Controller::new(
        Settings {
            power: false,
            mode: Mode::Auto,
            fan_level: 1,
            favorite_level: 0,
            child_lock: false,
            buzzer: true,
            brightness: 1,
        },
        None,
    )
}

fn front() -> Front {
    Front::new(
        Identity {
            fw: fw(),
            image: None,
            uid: None,
            last_stop: None,
        },
        0,
        purifier_profiles::Model::Mb3,
    )
}

fn pull(front: &mut Front, ctl: &Controller, now: u64) -> Vec<u8> {
    let mut out = [0u8; LINE_OUT];
    front
        .poll_tx(now, ctl.settings(), Snapshot::default(), &mut out)
        .unwrap_or_default()
        .to_vec()
}

/// Printable ASCII, CR, and one LF after that CR. Written from the rule.
struct Rule {
    buf: Vec<u8>,
    discard: bool,
    after_cr: bool,
}

impl Rule {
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

enum Pump {
    Quiet,
    Down,
}

struct Session {
    front: Front,
    ctl: Controller,
}

impl Session {
    fn open() -> Self {
        let mut ctl = ctl();
        let mut link = front();
        assert_eq!(pull(&mut link, &ctl, 0), b"model zhimi.airpurifier.mb3\r");
        link.on_bytes(1, b"ok\r", &mut ctl);
        assert_eq!(pull(&mut link, &ctl, 1), b"ble_config set 1182 0100\r");
        link.on_bytes(1, b"ok\r", &mut ctl);
        assert_eq!(pull(&mut link, &ctl, 1), b"mcu_version 0100\r");
        link.on_bytes(2, b"ok\r", &mut ctl);
        assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
        Self { front: link, ctl }
    }

    fn pump(&mut self, now: u64) -> Pump {
        loop {
            let tx = pull(&mut self.front, &self.ctl, now);
            if tx.is_empty() {
                return Pump::Quiet;
            }
            if tx == b"get_down\r" {
                return Pump::Down;
            }
            self.front.on_bytes(now, b"ok\r", &mut self.ctl);
        }
    }

    fn push(&mut self, now: u64, bytes: &[u8]) {
        self.front.on_bytes(now, bytes, &mut self.ctl);
    }
}

struct Spec {
    rule: Rule,
    deadline: Option<u64>,
    lines: Vec<Vec<u8>>,
}

impl Spec {
    fn new() -> Self {
        Self {
            rule: Rule::new(),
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
        self.rule.timeout();
        self.deadline = None;
    }

    fn note_down(&mut self, pump: &Pump, now: u64) {
        if matches!(pump, Pump::Down) {
            self.deadline = Some(now.saturating_add(REPLY_MS));
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            let Some(line) = self.rule.feed(byte) else {
                continue;
            };
            if self.deadline.take().is_some() {
                self.lines.push(line);
            }
        }
    }
}

fn replay(lines: &[Vec<u8>]) -> Settings {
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
    session.ctl.settings()
}

fn settings_of(chunks: &[(u64, Vec<u8>)]) -> (Settings, Settings) {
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
    (session.ctl.settings(), replay(&spec.lines))
}

fn assert_same(chunks: &[(u64, Vec<u8>)]) {
    let (raw, spec) = settings_of(chunks);
    assert_eq!(raw, spec);
}

#[test]
fn crlf_matches_the_line_rule() {
    assert_same(&[(10, b"down set_properties 2 2 true\r\n".to_vec())]);
    assert_same(&[(
        10,
        b"down set_properties 2 2 true\r\n\ndown set_properties 7 1 true\r".to_vec(),
    )]);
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
fn embedded_controls_do_not_change_settings() {
    let poisoned = [
        b"down set_proper\nties 2 2 true\r".to_vec(),
        b"down set_properties 2 2 fals\x08e\r".to_vec(),
        b"down set_properties 2 2 tru\x7fe\r".to_vec(),
    ];
    for line in poisoned {
        let (raw, spec) = settings_of(&[(10, line)]);
        assert!(
            !raw.power,
            "a control byte was edited out and power changed"
        );
        assert_eq!(raw, spec);
    }
    let (raw, spec) = settings_of(&[(10, b"down set_properties 2 2 true\r\n".to_vec())]);
    assert!(raw.power, "CR followed by one LF is a complete set");
    assert_eq!(raw, spec);
}

#[test]
fn a_later_lf_does_not_edit_the_next_command() {
    let mut session = Session::open();
    session.push(10, b"down set_properties 2 2 true\r\n");
    assert!(session.ctl.settings().power);
    let mut now = 10u64;
    let mut saw_down = false;
    for _ in 0..8 {
        let tx = pull(&mut session.front, &session.ctl, now);
        if tx == b"get_down\r" {
            saw_down = true;
            break;
        }
        if tx.is_empty() {
            now = now.saturating_add(POLL_MS);
            continue;
        }
        session.push(now, b"ok\r\n");
        now = now.saturating_add(1);
    }
    assert!(saw_down, "the following LF must arrive during get_down");
    session.push(now, b"\ndown set_properties 7 1 true\r");
    assert!(
        !session.ctl.settings().child_lock,
        "a second LF was skipped and the command ran"
    );
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::with_cases(64) })]
    #[test]
    fn accepted_lines_match_front_settings(
        stream in prop::collection::vec(any::<u8>(), 0..64),
        lengths in prop::collection::vec(0usize..24, 0..8),
        gaps in prop::collection::vec(0u64..4_000, 0..8),
    ) {
        let chunks = split_stream(&stream, &lengths, &gaps);
        let (raw, spec) = settings_of(&chunks);
        prop_assert_eq!(raw, spec);
    }
}
