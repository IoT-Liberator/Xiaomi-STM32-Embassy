//! One MIIO line in each direction while the application and its interrupt
//! handlers run on the packed firmware. Sizes are independent wire fixtures.
use crate::harness::unit::{MiioLink, Unit};
use cortexsim_core::mcu::Stop;

/// Legal repeated GETs give a deterministic 32-entry result, including
/// the per-address error for an unmapped property. Add whitespace before
/// the last field so both lines occupy 511 printable bytes plus CR.
fn full_lines() -> (String, String) {
    let batch = format!(
        "down get_properties{}{}",
        " 65535 65535".repeat(24),
        " 91 1".repeat(7)
    );
    let request = format!("{batch:<505} 91 60");
    let reply = format!(
        "result{}{} 91 60 0 2",
        " 65535 65535 -4001".repeat(24),
        " 91 1 0 1".repeat(7)
    );
    assert_eq!((request.len(), reply.len()), (511, 511));
    (request, reply)
}

#[test]
fn full_miio_lines_survive_a_delayed_consumer_and_repeated_polls() {
    let mut u = Unit::new(Default::default());
    u.on();
    let (request, reply) = full_lines();
    let before = u.host().results.len();
    let first = u.host().sent.len();
    u.host().queue.push_back(request.clone());
    // Stop thread mode just as the peer starts its reply to get_down.
    // The first complete 115200 8N1 byte takes about 87 us.
    let deadline = u.now_ms() + 2000;
    while !u.host().queue.is_empty() {
        assert!(u.now_ms() < deadline, "missing poll");
        let board = &mut u.board.b;
        assert_eq!(board.run_until_ns(board.mcu.ns() + 50_000), Stop::Reached);
    }
    let idle = u.endless_loop();
    let resume = u.go_to(idle);
    u.run(46); // One 512-byte line takes about 44.4 ms. UART IRQs stay live.
    assert_eq!(u.host().results.len(), before, "consumer was not stalled");
    assert_eq!(u.go_to(resume) & !1, idle);
    let resumed = u.now_ms();
    assert_eq!(u.wait_line("result ", 2000, resumed).unwrap(), reply);
    assert_eq!(u.host().results.len(), before + 1);

    for step in [1, 20, 80] {
        u.board.b.opts.host_step_ms = step;
        for _ in 0..3 {
            assert_eq!(u.ask(&request), reply);
        }
    }
    let host = &u.board.b.host;
    let sent = host.sent[first..].iter().filter(|(_, s)| s == &request);
    let received = &host.results[before..];
    assert_eq!(received.len(), 10);
    let latency_ms: Vec<_> = sent
        .zip(received)
        .map(|((start, _), (end, _))| end - start)
        .collect();
    assert_eq!(latency_ms.len(), 10);
    eprintln!(
        "{} full-line host round trips (ms), stalled then 1/20/80 ms polling: {latency_ms:?}",
        u.id
    );
    assert_eq!(u.get(91, 60), "2");
    assert!(u.clock() > 0);
    assert_eq!(u.resets(), 0);
}
