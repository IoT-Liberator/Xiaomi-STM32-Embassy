//! The main loop of the Elite, 4, 4 Pro and Smartmi drives the motor and has a deadline of
//! 150 ms: a hang ends the run soon after it, and no step of the work comes near it. The 3H
//! drives its motor from an interrupt (`supervisor_deadline.rs`).

mod harness;

use harness::any_board::{MiioLink, Unit};

/// The main loop is late for the motor: that ends the run well before the watchdog acts.
/// The 3H drives its motor from an interrupt, which goes on.
#[test]
fn a_hang_stops_the_fan_within_200_ms() {
    let mut u = Unit::running();
    u.hang();
    u.run(140);
    assert!(u.clock() > 0 && u.resets() == 0, "{}: too early", u.id);
    u.run(30);
    assert_eq!((u.clock(), u.resets()), (0, 1), "{}", u.id);
}

/// How long the main loop of the four takes for a pass and for its longest step, which
/// has to end before the motor's deadline of 150 ms. Also with parts that do not answer
/// and a host that never stops writing.
#[test]
fn no_step_comes_near_the_deadline() {
    let mut longest = (0.0, 0.0);
    for what in ["start", "running", "busy host", "doors", "no storage, tag or climate sensor", "no tag"] {
        let results = std::thread::scope(|scope| {
            // Pass: the main loop notes its first step. Step: the deadline's count restarts.
            [false, true].map(|steps| scope.spawn(move || gaps(what, steps))).map(|t| t.join().unwrap())
        });
        let [pass, step] = results;
        eprintln!("{what}: pass {pass:.0} ms, step {step:.0} ms");
        longest = (pass.max(longest.0), step.max(longest.1));
    }
    assert!(longest.1 < 100.0, "a step of {:.0} ms", longest.1);
}

/// The longest time in ms between two writes.
fn gaps(what: &str, steps: bool) -> f64 {
    let mut u = Unit::fresh();
    let at = match (steps, u.id) {
        (true, "vb4") => 0x4000_0424,
        (true, _) => 0x4000_0824,
        (false, "meb1") => 0x4000_2868,
        (false, _) => 0x4000_6C1C,
    };
    let b = u.one_of_four();
    if what.starts_with("no storage") {
        b.mcu.sys.p.f4.i2c_devs.borrow_mut().iter_mut().for_each(Vec::clear);
    }
    if what == "no tag" {
        b.rfid.as_ref().unwrap().borrow_mut().tag = None;
    }
    let from_start = what == "start" || what.starts_with("no ");
    if !from_start {
        u.run(8000);
    }
    let b = u.one_of_four();
    b.mcu.sys.watch_writes(Some((at, at + 4)));
    let mut log = vec![];
    let (s, p, v) = u.favorite_run()[0];
    for n in 0..120 {
        let b = u.one_of_four();
        match what {
            "busy host" => {
                b.host.queue.push_back(format!("down set_properties {}", ["5 1 true", "6 1 true", "8 1 false", "2 4 2"][n % 4]));
                b.host.queue.push_back("down get_properties 2 1 2 2 3 1 3 4 3 6 3 7 3 8 4 1 4 3 91 1 91 3 91 5".into());
            }
            "doors" => b.set_guard(n % 8 < 3),
            _ => {}
        }
        if n % 10 == 5 {
            b.host.queue.push_back(format!("down set_properties {s} {p} {v}"));
        }
        u.run(100);
        let b = u.one_of_four();
        log.extend(b.mcu.sys.take_watched_writes());
    }
    assert_eq!(u.resets(), 0, "{} {what}: a reset", u.id);
    let b = u.one_of_four();
    let clocks = b.mcu.sys.p.f4.clocks.borrow();
    let times: Vec<f64> = log.iter().filter(|w| w.1 == at && (steps || w.2 & 0xFF == 1)).map(|w| clocks.ns(w.0) as f64 / 1e6).collect();
    assert!(times.len() > 100, "{what}: only {} writes", times.len());
    times.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max)
}
