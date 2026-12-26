//! UART line, batch and reply capacity including all-or-nothing SET behaviour.

use super::{request, ALL, CA4, COMMAND_ERROR, LEGACY, NUMERIC, ZA3, ZA4, ZA5};

#[test]
fn oversized_frames_are_discarded_until_cr() {
    for board in ALL {
        let mut m = board.boot();
        let p = board.dialect;
        let mut overlong = p.turn_on[..p.turn_on.len() - 1].to_vec();
        overlong.resize(512, b' ');
        overlong.push(b'\r');
        request(&mut m, &overlong, b"");
        let mut full = p.read[..p.read.len() - 1].to_vec();
        full.resize(511, b' ');
        full.push(b'\r');
        m.exchange(&full, p.off);
    }
}

#[test]
fn numeric_statuses_that_fit_the_frame_are_all_returned() {
    let command = format!(
        "down set_properties{} 2 1 true 2 1 false\r",
        " 65535 65535 0".repeat(27)
    );
    let expected = format!("result{} 2 1 0 2 1 0\r", " 65535 65535 -4003".repeat(27));
    for board in [CA4, ZA5] {
        let mut m = board.boot();
        request(&mut m, command.as_bytes(), expected.as_bytes());
        request(&mut m, NUMERIC.read, NUMERIC.off);
    }
}

#[test]
fn a_malformed_batch_does_not_apply_its_prefix() {
    for board in [CA4, ZA5] {
        let mut m = board.boot();
        request(&mut m, b"down set_properties 2 1 true 2 6\r", COMMAND_ERROR);
        let oversized = format!("down set_properties{}\r", " 2 1 true".repeat(33));
        request(&mut m, oversized.as_bytes(), COMMAND_ERROR);
        request(&mut m, NUMERIC.read, NUMERIC.off);

        let command = format!("down set_properties{}\r", " 2 1 true".repeat(32));
        let expected = format!("result{}\r", " 2 1 0".repeat(32));
        request(&mut m, command.as_bytes(), expected.as_bytes());
        request(&mut m, NUMERIC.read, NUMERIC.on);
    }
}

#[test]
fn response_overflow_rejects_the_whole_transaction() {
    // At 510 bytes these replies have room only for one more byte before CR.
    let get = format!("down get_properties{}\r", " 65535 65535".repeat(28));
    let get_too_long = format!("down get_properties{} 2 1\r", " 65535 65535".repeat(28));
    let set_too_long = format!(
        "down set_properties 2 1 true{}\r",
        " 65535 65535 0".repeat(28)
    );
    for (board, status) in [(CA4, -4001), (ZA5, -4005)] {
        let mut m = board.boot();
        let full = format!("result{}\r", format!(" 65535 65535 {status}").repeat(28));
        request(&mut m, get.as_bytes(), full.as_bytes());
        request(&mut m, get_too_long.as_bytes(), COMMAND_ERROR);
        request(&mut m, set_too_long.as_bytes(), COMMAND_ERROR);
        request(&mut m, NUMERIC.read, NUMERIC.off);
    }

    let get = format!("down get_prop {}\r", vec!["\"x\""; 72].join(","));
    let full = format!("result {}\r", vec!["\"null\""; 72].join(","));
    let get_too_long = format!("down get_prop {}\r", vec!["\"x\""; 73].join(","));
    for board in [ZA3, ZA4] {
        let mut m = board.boot();
        request(&mut m, get.as_bytes(), full.as_bytes());
        request(
            &mut m,
            get_too_long.as_bytes(),
            b"error \"invalid arg\" -5001\r",
        );
        request(&mut m, LEGACY.read, LEGACY.off);
    }
}
