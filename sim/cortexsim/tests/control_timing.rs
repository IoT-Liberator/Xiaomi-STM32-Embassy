//! Measure the gap between control passes separately from motor deadline feeds.
//! A control pass may sleep until the next event. The motor cannot wait for it.
mod harness;
use cortexsim_core::mcu::Stop;
use harness::unit::{both, MiioLink, Slot, Transfer, Unit};

// CONTROL is written only by runtime/control.rs. The PM task can also
// write INPUT on 3H, so INPUT is not a control-loop timestamp.
const CONTROL: u32 = 3;

/// Time between main task passes and supervisor feeds, including a busy host,
/// moving contacts and buses with absent peripherals.
#[test]
fn the_supervisor_keeps_its_deadline_under_load() {
    let mut longest = (0.0, 0.0);
    for what in [
        "start",
        "running",
        "busy host",
        "doors",
        "no storage, tag or climate sensor",
        "no tag",
    ] {
        let results = std::thread::scope(|scope| {
            // Pass: control processes its event. Step: the deadline's count restarts.
            [false, true]
                .map(|steps| scope.spawn(move || gaps(what, steps)))
                .map(|t| t.join().unwrap())
        });
        let [pass, step] = results;
        eprintln!("{what}: pass {pass:.3} ms, step {step:.3} ms");
        longest = (pass.max(longest.0), step.max(longest.1));
    }
    assert!(longest.1 < 20.0, "a step of {:.0} ms", longest.1);
}

/// The longest time in ms between two writes.
fn gaps(what: &str, steps: bool) -> f64 {
    let mut u = Unit::fresh();
    let at = match (steps, u.id) {
        (true, "vb4") => 0x4000_0424,
        (true, _) => 0x4000_0824,
        (false, "mb3") => 0x2003_fff8,
        (false, "meb1") => 0x4000_2868,
        (false, _) => 0x4000_6C1C,
    };

    let sys = both!(u, b => b.mcu.sys.clone());
    if what.starts_with("no storage") {
        sys.p
            .f4
            .i2c_devs
            .borrow_mut()
            .iter_mut()
            .for_each(Vec::clear);
    }
    if what == "no tag" {
        match &mut u.board {
            Slot(s) => s.b.rfid.borrow_mut().tag = None,
            Transfer(s) => s.b.rfid.as_ref().unwrap().borrow_mut().tag = None,
        }
    }
    if what != "start" && !what.starts_with("no ") {
        u.run(8000);
    }
    let in_ram = !steps && u.id == "mb3";
    if in_ram {
        // The slot stores a tagged step byte in retained SRAM. The peripheral
        // write observer cannot see it. Resume without advancing virtual time.
        assert_eq!(sys.swd.add_watch(1, at, 4), 0);
    } else {
        sys.watch_writes(Some((at, at + 4)));
    }
    let mut times = Vec::new();
    let (s, p, v) = u.favorite_run()[0];
    for n in 0..120 {
        match what {
            "busy host" => {
                u.host().queue.push_back(format!(
                    "down set_properties {}",
                    ["5 1 true", "6 1 true", "8 1 false", "2 4 2"][n % 4]
                ));
                u.host().queue.push_back(
                    "down get_properties 2 1 2 2 3 1 3 4 3 6 3 7 3 8 4 1 4 3 91 1 91 3 91 5".into(),
                );
            }
            "doors" => u.door(n % 8 < 3),
            _ => {}
        }
        if n % 10 == 5 {
            u.host()
                .queue
                .push_back(format!("down set_properties {s} {p} {v}"));
        }
        if in_ram {
            let Slot(slot) = &mut u.board else {
                unreachable!()
            };
            let end = slot.b.mcu.ns() + 100_000_000;
            loop {
                match slot.b.run_until_ns(end) {
                    Stop::Reached => break,
                    Stop::Watch(addr, 1) if addr == at => {
                        if slot.word(at) >> 8 & 15 == CONTROL {
                            times.push(slot.b.mcu.ns() as f64 / 1e6);
                        }
                        slot.b.mcu.resume_watch();
                    }
                    other => panic!("unexpected simulation stop {other:?}"),
                }
            }
            harness::nothing_unmodelled(&sys);
        } else {
            u.run(100);
            let clocks = sys.p.f4.clocks.borrow();
            times.extend(
                sys.take_watched_writes()
                    .iter()
                    .filter(|w| w.1 == at && (steps || w.2 & 0xFF == CONTROL))
                    .map(|w| clocks.ns(w.0) as f64 / 1e6),
            );
        }
    }
    assert_eq!(u.resets(), 0, "{} {what}: a reset", u.id);
    assert!(times.len() > 100, "{what}: only {} writes", times.len());
    // A task that stops writing near the end must not shorten its worst gap.
    times.push(both!(u, b => b.mcu.ns()) as f64 / 1e6);
    times.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max)
}
