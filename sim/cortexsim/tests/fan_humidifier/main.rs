//! Independent radio transcripts for the simulation-only ARMv6-M appliance probe.

mod boot;
mod ca4;
mod ca4_bus;
mod capacity;
mod capture;
mod climate;
#[path = "../../../comparison/smartmi/scenarios.rs"]
mod comparison;
mod decision;
mod fan;
mod machine;
mod panel;
mod reports;
mod storage;

use machine::{Machine, Route};

#[derive(Clone, Copy)]
struct Board {
    selector: u32,
    route: Route,
    dialect: &'static Dialect,
}

struct Dialect {
    read: &'static [u8],
    off: &'static [u8],
    on: &'static [u8],
    turn_on: &'static [u8],
    accepted: &'static [u8],
    unsupported: &'static [u8],
}

const POLL: &[u8] = b"get_down\r";
const OK: &[u8] = b"result \"ok\"\r";
const COMMAND_ERROR: &[u8] = b"error \"command error\" -5001\r";

const LEGACY: Dialect = Dialect {
    read: b"down get_prop \"power\"\r",
    off: b"result \"off\"\r",
    on: b"result \"on\"\r",
    turn_on: b"down set_power \"on\"\r",
    accepted: OK,
    unsupported: b"error \"method not found\" -5000\r",
};

const NUMERIC: Dialect = Dialect {
    read: b"down get_properties 2 1\r",
    off: b"result 2 1 0 false\r",
    on: b"result 2 1 0 true\r",
    turn_on: b"down set_properties 2 1 true\r",
    accepted: b"result 2 1 0\r",
    unsupported: COMMAND_ERROR,
};

const CA4: Board = Board {
    selector: 1,
    route: Route::Pa9Pa10,
    dialect: &NUMERIC,
};
const ZA3: Board = Board {
    selector: 2,
    route: Route::Pb6Pb7,
    dialect: &LEGACY,
};
const ZA4: Board = Board {
    selector: 3,
    route: Route::Pb6Pb7,
    dialect: &LEGACY,
};
const ZA5: Board = Board {
    selector: 4,
    route: Route::Pb6Pb7,
    dialect: &NUMERIC,
};
const ZA4_V13: Board = Board { selector: 8, ..ZA4 };
const ZA5_V18: Board = Board { selector: 9, ..ZA5 };
const ALL: [Board; 6] = [CA4, ZA3, ZA4, ZA5, ZA4_V13, ZA5_V18];

impl Board {
    #[track_caller]
    fn boot(self) -> Machine {
        let mut m = Machine::new(self.selector, self.route);
        self.startup(&mut m);
        m
    }

    fn announcements(self) -> [String; 3] {
        comparison::identity(self.selector).map(|line| format!("{line}\r"))
    }

    #[track_caller]
    fn startup(self, m: &mut Machine) {
        let [first, second, ble] = self.announcements();
        m.exchange(b"", first.as_bytes());
        m.exchange(b"ok\r", second.as_bytes());
        m.exchange(b"ok\r", ble.as_bytes());
    }
}

#[track_caller]
fn request(m: &mut Machine, command: &[u8], reply: &[u8]) {
    m.exchange(b"ok\r", b"");
    m.advance(200, POLL);
    m.exchange(command, reply);
}

#[test]
fn reset_forgets_the_power_request() {
    for board in ALL {
        let mut m = board.boot();
        let p = board.dialect;
        m.exchange(p.turn_on, b""); // no poll yet
        request(&mut m, p.read, p.off);
        request(&mut m, p.turn_on, p.accepted);
        request(&mut m, p.read, p.on);
        m.reset();
        board.startup(&mut m);
        request(&mut m, p.read, p.off);
    }
}

#[test]
fn timeouts_resynchronize_the_model_poll_and_result() {
    for board in ALL {
        let mut m = board.boot();
        let p = board.dialect;
        m.advance(999, b"");
        m.advance(1, board.announcements()[2].as_bytes());
        m.exchange(b"ok\r", b"");
        m.advance(199, b"");
        m.advance(1, POLL);
        m.exchange(b"down ", b"");
        m.advance(1000, POLL);
        // An entire well-formed SET now belongs to the stale partial line.
        m.exchange(p.turn_on, b"");
        m.exchange(b"\ndown \xff\r", b"");
        m.exchange(&p.read[..5], b"");
        m.exchange(&p.read[5..], p.off);
        m.exchange(p.turn_on, b""); // awaiting result acknowledgement
        m.advance(1000, POLL);
        let [first, second, _] = board.announcements();
        let (model, version) = if board.selector == 1 {
            (COMMAND_ERROR, COMMAND_ERROR)
        } else {
            (first.as_bytes(), second.as_bytes())
        };
        m.exchange(b"down MIIO_model_req\r", model);
        request(&mut m, b"down MIIO_mcu_version_req\r", version);
        request(&mut m, b"down none\r", b"");
        m.advance(200, POLL);
        m.exchange(p.read, p.off);
    }
}

#[test]
fn update_requests_do_not_change_the_session_or_power() {
    for board in ALL {
        let mut m = board.boot();
        for update in [
            "down update_fw\r",
            "down update_fw auto\r",
            "down update_fw force\r",
        ] {
            request(&mut m, update.as_bytes(), board.dialect.unsupported);
        }
        request(&mut m, board.dialect.read, board.dialect.off);
    }
}

#[test]
fn legacy_fans_require_power_and_preserve_speed_after_rejection() {
    for board in [ZA3, ZA4] {
        let mut m = board.boot();
        request(&mut m, NUMERIC.turn_on, LEGACY.unsupported);
        request(
            &mut m,
            b"down set_speed_level 50\r",
            b"error \"device_poweroff\" -6011\r",
        );
        request(&mut m, LEGACY.turn_on, OK);
        request(&mut m, b"down set_speed_level 63\r", OK);
        request(
            &mut m,
            b"down set_speed_level 101\r",
            b"error \"invalid arg\" -5001\r",
        );
        request(&mut m, b"down set_angle 90\r", OK);
        request(
            &mut m,
            b"down get_prop \"speed_level\",\"angle\",\"angle_enable\",\"battery\"\r",
            b"result 63,90,\"on\",\"null\"\r",
        );
    }
}

#[test]
fn ca4_distinguishes_settings_from_missing_measurements() {
    let mut m = CA4.boot();
    request(&mut m, LEGACY.turn_on, COMMAND_ERROR);
    request(
        &mut m,
        b"down set_properties 2 6 65 2 1 true 2 7 12\r",
        b"result 2 6 0 2 1 0 2 7 -4002\r",
    );
    request(
        &mut m,
        b"down set_properties 2 6 81 2 1 0\r",
        b"result 2 6 -4002 2 1 -4002\r",
    );
    request(
        &mut m,
        b"down get_properties 2 1 2 6 2 7 3 7 3 9\r",
        b"result 2 1 0 true 2 6 0 65 2 7 -4004 3 7 -4004 3 9 -4004\r",
    );
}

#[test]
fn za5_angle_enables_swing_and_preserves_speed() {
    let mut m = ZA5.boot();
    request(&mut m, LEGACY.turn_on, COMMAND_ERROR);
    request(
        &mut m,
        b"down set_properties 2 1 true 2 5 90 6 8 45\r",
        b"result 2 1 0 2 5 0 6 8 0\r",
    );
    request(
        &mut m,
        b"down set_properties 2 5 29 7 1 40\r",
        b"result 2 5 -4003 7 1 -4002\r",
    );
    request(
        &mut m,
        b"down get_properties 2 3 2 5 6 8 7 1 7 7\r",
        b"result 2 3 0 true 2 5 0 90 6 8 0 45 7 1 -4004 7 7 -4004\r",
    );
}

#[test]
fn fan_delay_starts_at_the_request_even_one_ms_before_a_second_boundary() {
    let legacy: (&[u8], &[u8]) = (b"down set_poweroff_time 1\r", OK);
    let numeric: (&[u8], &[u8]) = (b"down set_properties 2 10 1\r", b"result 2 10 0\r");
    for (board, (delay, reply)) in [(ZA3, legacy), (ZA4, legacy), (ZA5, numeric)] {
        let mut m = board.boot();
        let p = board.dialect;
        request(&mut m, p.turn_on, p.accepted);
        m.exchange(b"ok\r", b"");
        m.advance(799, POLL); // now 999 ms
        m.exchange(delay, reply);
        m.exchange(b"ok\r", b"");
        m.advance(800, POLL); // 1799 ms
        m.exchange(p.read, p.on);
        request(&mut m, p.read, p.off); // 1999 ms
    }
}

#[test]
fn a_partial_ack_cannot_cross_an_identity_retry() {
    for board in ALL {
        let mut m = board.boot();
        m.exchange(b"ok", b"");
        m.advance(1000, board.announcements()[2].as_bytes());
        m.exchange(b"\r", b"");
        m.advance(200, b"");
        request(&mut m, board.dialect.read, board.dialect.off);
    }
}

#[test]
fn za5_distinguishes_invalid_values_from_missing_handlers() {
    for board in [ZA5, ZA5_V18] {
        let mut m = board.boot();
        request(&mut m, NUMERIC.turn_on, NUMERIC.accepted);
        request(
            &mut m,
            b"down set_properties 2 2 5\r",
            b"result 2 2 -4003\r",
        );
        request(&mut m, b"down set_properties 7 1 43\r", b"result -4006\r");
        request(
            &mut m,
            b"down get_properties 99 99 2 1\r",
            b"result 99 99 -4005 2 1 0 true\r",
        );
    }
}

#[test]
fn candidate_satisfies_every_shared_radio_oracle() {
    for board in ALL {
        for &(fixture, script) in comparison::scripts(board.selector) {
            let mut machine = Machine::new(board.selector, board.route);
            if fixture == comparison::Fixture::NoEeprom {
                machine.write_input(0x40, 1);
            }
            board.startup(&mut machine);
            if let comparison::Fixture::AfterClimateSample(frame) = fixture {
                match board.selector {
                    1 => ca4_bus::shared_sample(&mut machine, frame),
                    4 | 9 => climate::shared_sample(&mut machine, frame),
                    _ => panic!("missing climate fixture"),
                }
            }
            if fixture == comparison::Fixture::Sustained {
                capture::sweep(&mut machine, script);
                continue;
            }
            for case in script {
                eprintln!(
                    "checking candidate selector={} case={}",
                    board.selector, case.name
                );
                let line = format!("down {}\r", case.command);
                let reply = format!("{}\r", case.expected);
                request(&mut machine, line.as_bytes(), reply.as_bytes());
            }
        }
    }
}
