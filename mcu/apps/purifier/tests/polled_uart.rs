//! Exercise the segment board polling adapter with independent TXE and TC
//! signals. The sensor can keep streaming during both phases of a command.
use drv_pms::{Kind, Reading, encode};
use purifier::PolledInputs;

const VERSION: [u8; 4] = [0x11, 1, 0x1e, 0xd0];
const SERIAL: [u8; 4] = [0x11, 1, 0x1f, 0xcf];

fn sample(inputs: &mut PolledInputs, at: u64, pm: u16) {
    for byte in encode(Reading::new(Kind::H43, pm)) {
        inputs.particles(at, Some(byte));
    }
    assert_eq!(inputs.particles(at, None), Some((at, pm)));
}

fn load(inputs: &mut PolledInputs, start: u64, command: [u8; 4]) {
    for (i, expected) in command.into_iter().enumerate() {
        let mut written = None;
        inputs.particle_tx(
            start + i as u64,
            |byte| {
                written = Some(byte);
                true
            },
            || panic!("the final byte is still in TDR"),
        );
        assert_eq!(written, Some(expected));
    }
}

fn drain(inputs: &mut PolledInputs, at: u64, complete: bool) {
    let mut checked = false;
    inputs.particle_tx(
        at,
        |_| panic!("no more bytes while waiting for TC"),
        || {
            checked = true;
            complete
        },
    );
    assert!(checked);
}

fn idle(inputs: &mut PolledInputs, at: u64) {
    inputs.particle_tx(
        at,
        |_| panic!("unexpected write"),
        || panic!("unexpected TC poll"),
    );
}

#[test]
fn response_window_starts_after_the_last_stop_bit() {
    let mut inputs = PolledInputs::new(false);
    sample(&mut inputs, 0, 20);
    load(&mut inputs, 0, VERSION);
    drain(&mut inputs, 4, false);
    sample(&mut inputs, 36, 21);
    drain(&mut inputs, 40, true);
    idle(&mut inputs, 503); // 500 ms after TDR, only 463 ms after TC.
    idle(&mut inputs, 539);
    load(&mut inputs, 540, SERIAL);
    assert_eq!(inputs.particles(545, None), Some((36, 21)));
    assert_eq!(inputs.particles(5036, None), None);
}

#[test]
fn completion_can_share_a_pass_with_the_first_byte_of_the_answer() {
    let mut inputs = PolledInputs::new(false);
    sample(&mut inputs, 0, 20);
    load(&mut inputs, 0, VERSION);
    drain(&mut inputs, 5, true);
    let mut reply = vec![0x16, 14, 0x1e];
    reply.extend(b"PM V3.01.1.01");
    reply.push(
        reply
            .iter()
            .copied()
            .fold(0u8, u8::wrapping_add)
            .wrapping_neg(),
    );
    for (i, byte) in reply.into_iter().enumerate() {
        let at = 5 + i as u64;
        if i != 0 {
            idle(&mut inputs, at);
        }
        inputs.particles(at, Some(byte));
    }
    load(&mut inputs, 22, SERIAL);
    assert_eq!(inputs.particles(26, None), Some((0, 20)));
}

#[test]
fn blocked_tdr_and_stalled_shift_register_share_the_command_deadline() {
    for blocked in [false, true] {
        let mut inputs = PolledInputs::new(false);
        sample(&mut inputs, 0, 20);
        for at in 0..55 {
            inputs.particle_tx(
                at,
                |byte| {
                    assert_eq!(byte, VERSION[0]);
                    false
                },
                || panic!("TC from a previous packet cannot complete this command"),
            );
        }
        if !blocked {
            load(&mut inputs, 55, VERSION);
            drain(&mut inputs, 59, false);
        }
        idle(&mut inputs, 60); // report the failed write without replaying it
        load(&mut inputs, 61, SERIAL);
    }
}

#[test]
fn serial_reply_survives_sample_expiry_but_never_a_sensor_swap() {
    use miot_session::{Properties, Value::Int, numeric};
    use purifier_boards::{MB4, MB4A, RMB1};
    for board in [&MB4, &MB4A, &RMB1] {
        let mut unit = purifier::Appliance::with_segments(board);
        let mut inputs = PolledInputs::new(false);
        for b in encode(Reading::new(Kind::H43, 0)) {
            inputs.sample_particles(&mut unit, 0, Some(b));
        }
        load(&mut inputs, 0, VERSION);
        drain(&mut inputs, 4, true);
        load(&mut inputs, 504, SERIAL);
        drain(&mut inputs, 508, true);
        let mut reply = vec![0x16, 11, 0x1f, 0, 1, 0, 2, 0, 3, 0, 4, 0xab, 0xcd];
        reply.push(
            reply
                .iter()
                .copied()
                .fold(0u8, u8::wrapping_add)
                .wrapping_neg(),
        );
        for byte in reply {
            inputs.sample_particles(&mut unit, 510, Some(byte));
        }
        let id = unit.identity();
        for now in [511, 5000] {
            inputs.sample_particles(&mut unit, now, None);
            let answer =
                numeric::reply("down get_properties 91 2 91 13 91 14", &mut unit, &id).unwrap();
            assert_eq!(
                answer.as_bytes(),
                b"result 91 2 0 850 91 13 0 \"0001000200030004abcd\" 91 14 0 \"H43\"\r"
            );
            assert_eq!(
                unit.read_numeric(3, 4),
                if now == 511 { Ok(Int(0)) } else { Err(-4004) }
            );
        }
        for b in encode(Reading::new(Kind::H42, 0)) {
            inputs.sample_particles(&mut unit, 5001, Some(b));
        }
        assert_eq!(unit.read_numeric(91, 13), Err(-4004));
        assert_eq!(unit.read_numeric(91, 2), Ok(Int(846)));
    }
}
