//! Wire and memory expectations are independent of the product resolver.
use appliance::Execution;
use purifier_profiles::{
    Product, Target,
    catalogue::{Protocol, mb3, mb4},
    numeric::Session,
};

#[test]
fn registered_uart_adapters_reserve_only_their_own_buffers() {
    for target in Target::all() {
        let plan = target.product().resolve_resources().unwrap();
        let radio = plan.transport.radio;
        let pm = plan.transport.particles;
        assert_eq!((radio.frame.payload, radio.frame.wire), (511, 512));
        assert_eq!((pm.frame.payload, pm.frame.wire), (52, 56));
        assert_eq!(pm.frame.staging, 32 + 56);
        assert_eq!(radio.tx_us, 44445);
        if matches!(target.id(), "mb4" | "mb4a" | "rmb1") {
            assert_eq!(plan.memory.radio_rx.len, 32);
            assert_eq!((radio.rx, radio.tx, radio.read_chunk), (32, 0, 1));
            assert_eq!(radio.frame.staging, 512);
            assert_eq!((pm.rx, pm.tx, pm.read_chunk), (0, 0, 1));
            assert_eq!((pm.receive_slots, pm.send_slots), (0, 0));
            assert_eq!(pm.tx_us, 7292);
            assert_eq!(pm.stream, None);
        } else {
            assert_eq!(plan.memory.radio_rx.len, 0);
            assert_eq!((radio.rx, radio.tx, radio.read_chunk), (512, 512, 128));
            assert_eq!(radio.frame.staging, 511);
            assert_eq!((pm.rx, pm.tx, pm.read_chunk), (128, 41, 32));
            assert_eq!((pm.receive_slots, pm.send_slots), (16, 1));
            assert_eq!(pm.tx_us, 42709);
            assert_eq!(pm.stream, Some((120, 116)));
        }
        let gesture = plan.transport.gestures;
        assert_eq!(gesture.is_some(), target.id() == "za1");
        if let Some(port) = gesture {
            assert_eq!(
                (port.frame.payload, port.frame.wire, port.frame.staging),
                (1, 5, 0)
            );
            assert_eq!((port.rx, port.tx, port.tx_us), (64, 1, 0));
            assert_eq!(port.stream, Some((65, 63)));
        }
    }
}

#[test]
fn scheduling_and_handshake_never_select_the_uart_adapter() {
    let original = mb3::PRODUCT.transport();
    for execution in [Execution::AsyncTasks, Execution::Cooperative] {
        let alternate = Product {
            execution,
            protocol: Protocol::Numeric(Session::Factory(&mb4::protocol::PROFILE)),
            ..mb3::PRODUCT
        };
        alternate.check_bindings().unwrap();
        let plan = alternate.resolve_resources().unwrap().transport;
        assert_eq!(plan.particles, original.particles);
        assert_eq!(plan.gestures, original.gestures);
        assert_eq!((plan.radio.rx, plan.radio.tx), (512, 512));
        // The numeric line and delegated notice ACK parser retain separate arrays.
        assert_eq!(plan.radio.frame.staging, 512 + 511);
        assert_eq!(
            plan.control_wake_ms,
            if execution == Execution::AsyncTasks {
                5
            } else {
                1
            }
        );
    }
}

#[test]
fn either_reader_can_resynchronize_a_fixed_measurement_and_a_length_prefixed_answer() {
    // Use independent byte fixtures. The 52-byte Cubic payload exercises
    // generic framing only. An identity query further restricts the answer.
    let mut reading = [0; 32];
    reading[..4].copy_from_slice(&[0x42, 0x4d, 0, 28]);
    reading[31] = 0xab;
    let mut answer = [0; 56];
    answer[..3].copy_from_slice(&[0x16, 53, 0x0b]);
    answer[55] = 0xaa;
    for port in [mb3::PRODUCT.transport(), mb4::PRODUCT.transport()] {
        for bytes in [&reading[..], &answer[..]] {
            let mut damaged = bytes.to_vec();
            *damaged.last_mut().unwrap() ^= 1;
            let mut fixed = drv_pms::Parser::new();
            let mut variable = drv_pms::cubic::AnswerParser::new();
            let stream = [damaged.as_slice(), bytes].concat();
            let mut accepted = Vec::new();
            for batch in stream.chunks(port.particles.read_chunk) {
                for &byte in batch {
                    if fixed.push(byte).is_some() {
                        accepted.push(32);
                    }
                    if let Some(reply) = variable.push(byte) {
                        accepted.push(reply.data().len() + 4);
                    }
                }
            }
            assert_eq!(accepted, [bytes.len()]);
        }
    }
}
