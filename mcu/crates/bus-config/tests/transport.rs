//! Test-only wire formats. Only the limits cross into the production resolver.
use bus_config::{
    UartDevice,
    transport::{Frame, Receive, Transmit, TransportResolver},
};

const PORT: UartDevice = UartDevice {
    name: "fixture",
    baud: 9600,
};

#[test]
fn frame_size_and_arrival_rate_are_independent() {
    // A fixed two-byte reading. Eight samples are sent back-to-back.
    let pair = TransportResolver {
        port: PORT,
        frame: Frame {
            payload: 2,
            wire: 2,
            staging: 2,
        },
        receive: Receive::Burst {
            frames: 8,
            chunk: 3,
        },
        transmit: Transmit::Whole(1),
    };
    let polled = pair.resolve();
    assert_eq!((polled.rx, polled.tx, polled.read_chunk), (16, 1, 3));
    let stream = TransportResolver {
        receive: Receive::Stream {
            gap_ms: 60,
            chunk: 3,
            queued_bytes: 12,
        },
        ..pair
    };
    let continuous = stream.resolve();
    // In 60 ms an arbitrary phase permits 58 arrivals. A byte per read
    // uses up four queue slots just as quickly as four full reads do.
    assert_eq!(continuous.stream, Some((60, 58)));
    assert_eq!((continuous.rx, continuous.receive_slots), (64, 4));
    let mut consumed = 0;
    for t in (60..=6000).step_by(60) {
        let arrived = (t * 960usize).div_ceil(1000);
        assert!(arrived - consumed <= continuous.rx);
        consumed = arrived;
    }
    assert_eq!(consumed, 5760);
    let faster = TransportResolver {
        port: UartDevice {
            baud: 19200,
            ..PORT
        },
        ..stream
    }
    .resolve();
    assert_eq!(faster.rx, 128);
    assert_eq!(faster.frame, continuous.frame);
    assert_eq!(faster.tx, continuous.tx);
}

#[test]
fn a_delimiter_counts_towards_each_wire_frame_and_only_once_in_shared_staging() {
    let line = TransportResolver {
        port: PORT,
        frame: Frame {
            payload: 9,
            wire: 10,
            staging: 10,
        },
        receive: Receive::Burst {
            frames: 2,
            chunk: 1,
        },
        transmit: Transmit::Whole(10),
    };
    assert_eq!(line.resolve().rx, b"123456789\r987654321\r".len());
    let streamed = TransportResolver {
        receive: Receive::Dma { half: 4 },
        transmit: Transmit::Incremental(10),
        ..line
    }
    .resolve();
    assert_eq!(
        (streamed.rx, streamed.tx, streamed.frame.staging),
        (8, 0, 10)
    );
    assert_eq!(streamed.tx_us, line.resolve().tx_us);
}

// Synthetic packets use one length byte and a trailing CRC-8. Only the
// payload escapes 0x7d. The receiver commits a value after checking the CRC.
fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0_u8;
    for byte in data {
        crc ^= byte;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x80 == 0 { 0 } else { 7 };
        }
    }
    crc
}

#[test]
fn escaped_payloads_fit_the_wire_budget_and_are_invisible_until_the_crc() {
    const PLAN: bus_config::transport::Transport = TransportResolver {
        port: PORT,
        frame: Frame {
            payload: 3,
            wire: 1 + 2 * 3 + 1,
            staging: 3,
        },
        receive: Receive::Burst {
            frames: 1,
            chunk: 2,
        },
        transmit: Transmit::Whole(1),
    }
    .resolve();
    for payload in [&[0x7d_u8; 3][..], &[1, 0x7d], &[9]] {
        let mut wire = vec![payload.len() as u8];
        for &byte in payload {
            if byte == 0x7d {
                wire.push(byte);
            }
            wire.push(byte);
        }
        wire.push(crc8(payload));
        assert!(wire.len() <= PLAN.rx);
        assert_eq!(wire.len() == PLAN.rx, payload.len() == 3);
        for corruption in [0, 1] {
            *wire.last_mut().unwrap() ^= corruption;
            let mut staging = [0; PLAN.frame.staging];
            let mut escaped = false;
            let mut n = 0;
            let mut committed = None;
            for batch in wire[1..].chunks(PLAN.read_chunk) {
                for &byte in batch {
                    assert!(committed.is_none());
                    if n == usize::from(wire[0]) {
                        if crc8(&staging[..n]) == byte {
                            committed = Some(staging[..n].to_vec());
                        }
                    } else if byte == 0x7d && !escaped {
                        escaped = true;
                    } else {
                        staging[n] = byte;
                        n += 1;
                        escaped = false;
                    }
                }
            }
            assert_eq!(committed.as_deref(), (corruption == 0).then_some(payload));
        }
    }
}
