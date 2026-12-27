//! The MIIO line rule through [`HostLink`].
//!
//! A line is printable ASCII (`0x20..=0x7E`) ended by CR. One LF immediately after that
//! CR is part of the terminator. Any other byte poisons the line until the next CR.
//! The shared test module implements that rule. It does not call the device. Replaying the lines it
//! accepts must leave the same settings as feeding the raw bytes.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::unreadable_literal
)]

mod common;
#[path = "../../miio-device/tests/common/expected_lines.rs"]
mod expected_lines;

use common::{ctl, new_link, pull, ready_to_poll};
use expected_lines::{ExpectedLines, Pump, split_stream};
use link_service::HostLink;
use miio_device::{POLL_MS, REPLY_MS};
use proptest::prelude::*;
use purifier_core::{Controller, Settings};

struct Session {
    link: HostLink,
    ctl: Controller,
}

impl Session {
    fn open() -> Self {
        let mut ctl = ctl();
        let mut link = new_link();
        ready_to_poll(&mut link, &mut ctl);
        Self { link, ctl }
    }

    fn pump(&mut self, now: u64) -> Pump {
        loop {
            let tx = pull(&mut self.link, &self.ctl, now);
            if tx.is_empty() {
                return Pump::Quiet;
            }
            if tx == b"get_down\r" {
                return Pump::Down;
            }
            self.link.on_bytes(now, b"ok\r", &mut self.ctl);
        }
    }

    fn push(&mut self, now: u64, bytes: &[u8]) {
        self.link.on_bytes(now, bytes, &mut self.ctl);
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
    (session.ctl.settings(), replay(&spec.lines))
}

fn assert_same(chunks: &[(u64, Vec<u8>)]) {
    let (raw, spec) = settings_of(chunks);
    assert_eq!(raw, spec);
}

#[test]
fn a_line_may_end_in_cr_lf() {
    assert_same(&[(10, b"down set_properties 2 2 true\r\n".to_vec())]);
    assert_same(&[(
        10,
        b"down set_properties 2 2 true\r\n\ndown set_properties 7 1 true\r".to_vec(),
    )]);
}

#[test]
fn a_line_with_a_control_byte_changes_no_setting() {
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
fn a_second_lf_spoils_the_next_command() {
    let mut session = Session::open();
    session.push(10, b"down set_properties 2 2 true\r\n");
    assert!(session.ctl.settings().power);
    let mut now = 10u64;
    let mut saw_down = false;
    for _ in 0..8 {
        let tx = pull(&mut session.link, &session.ctl, now);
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
    fn any_byte_stream_changes_only_what_its_valid_lines_say(
        stream in prop::collection::vec(any::<u8>(), 0..64),
        lengths in prop::collection::vec(0usize..24, 0..8),
        gaps in prop::collection::vec(0u64..4_000, 0..8),
    ) {
        let chunks = split_stream(&stream, &lengths, &gaps);
        let (raw, spec) = settings_of(&chunks);
        prop_assert_eq!(raw, spec);
    }
}
