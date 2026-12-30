//! Expected waveforms for the four sequenced buzzers. Measure the live
//! timer output, including rests, independently of the firmware tables.

use crate::harness::{
    image::{reference_board_id, transfer_with_tag},
    profile,
    sim::{MiioLink, TransferSim},
};
use cortexsim_purifier::board::AfterReset;

type Notes = &'static [(u32, u32)];

struct Chimes {
    boot: Notes,
    power_on: Notes,
    power_off: Notes,
    mode: Notes,
    locked: Notes,
    muted_lock: Notes,
    opened: Notes,
    closed: Notes,
}

fn expected(id: &str) -> Chimes {
    const FOUR_LOCK: Notes = &[(3171, 100), (0, 100), (3171, 100), (0, 100), (3171, 100)];
    const PRO_LOCK: Notes = &[(1976, 61), (0, 61), (1976, 61), (0, 61), (1976, 61)];
    const PRO_DOWN: Notes = &[(1568, 122), (1760, 122), (1976, 122)];
    const ELITE_DOWN: Notes = &[(2179, 156), (2445, 156), (2747, 1000)];
    match id {
        "mb5" => Chimes {
            boot: &[(3171, 300)],
            power_on: &[(3171, 100)],
            power_off: &[(3171, 300)],
            mode: &[(2445, 100)],
            locked: FOUR_LOCK,
            muted_lock: FOUR_LOCK,
            opened: &[(3171, 300)],
            closed: &[(3171, 100), (0, 100), (3171, 100)],
        },
        "vb4" => Chimes {
            boot: PRO_DOWN,
            power_on: &[
                (1318, 153),
                (1568, 153),
                (2093, 153),
                (1976, 153),
                (0, 153),
                (1568, 153),
            ],
            power_off: PRO_DOWN,
            mode: &[(2445, 100)],
            locked: PRO_LOCK,
            muted_lock: PRO_LOCK,
            opened: PRO_DOWN,
            closed: &[(1318, 122), (1046, 122)],
        },
        "meb1" => Chimes {
            boot: ELITE_DOWN,
            power_on: &[
                (1832, 155),
                (2179, 155),
                (2907, 155),
                (2747, 280),
                (2179, 1000),
            ],
            power_off: ELITE_DOWN,
            mode: &[(2445, 1000)],
            locked: &[(2445, 1000)],
            muted_lock: &[],
            // Three strikes at the same frequency share one timer waveform.
            opened: &[(2747, 1412)],
            closed: &[(2445, 1000)],
        },
        "za1" => Chimes {
            boot: &[(2494, 200)],
            // This panel acknowledges local keys, never radio changes.
            power_on: &[],
            power_off: &[],
            mode: &[],
            locked: &[],
            muted_lock: &[],
            opened: &[(2494, 300)],
            closed: &[(2494, 100), (0, 50), (2494, 100)],
        },
        _ => unreachable!(),
    }
}

/// The notes heard since `from` (ps): whole Hz and ms.
fn heard(s: &TransferSim, from: u64) -> Vec<(u32, u32)> {
    let b = s.b.buzzer.borrow();
    let end = s.b.now_ps();
    // The same note again is only the simulator's bookkeeping.
    let mut out: Vec<(u32, u64)> = Vec::new();
    for (i, (t, w)) in b.history.iter().enumerate().filter(|(_, h)| h.0 >= from) {
        let until = b.history.get(i + 1).map_or(end, |n| n.0);
        let hz = if (0.01..0.99).contains(&w.duty()) {
            w.freq_hz().round() as u32
        } else {
            0
        };
        match out.last_mut() {
            Some(n) if n.0 == hz => n.1 += until - t,
            _ => out.push((hz, until - t)),
        }
    }
    // The registers of a new note are written one after the other.
    out.retain(|n| n.1 > 1_000_000_000);
    // Count rests between notes, never the idle time before or after a melody.
    while out.last().is_some_and(|n| n.0 == 0) {
        out.pop();
    }
    out.iter()
        .skip_while(|n| n.0 == 0)
        .map(|n| (n.0, (n.1 as f64 / 1e9).round() as u32))
        .collect()
}

#[track_caller]
fn expect(s: &mut TransferSim, command: Option<((u32, u32), &str)>, notes: Notes) {
    let from = s.b.now_ps();
    if let Some(((service, property), value)) = command {
        s.change(service, property, value);
    }
    s.run(2000);
    compare(s, from, notes);
}

#[track_caller]
fn compare(s: &TransferSim, from: u64, notes: Notes) {
    let got = heard(s, from);
    assert_eq!(got.len(), notes.len(), "{got:?} expected {notes:?}");
    for (g, n) in got.iter().zip(notes) {
        assert!(
            g.0.abs_diff(n.0) <= n.0 / 200 && g.1.abs_diff(n.1) <= 2,
            "heard {got:?}, expected {notes:?}"
        );
    }
}

pub fn plays_its_chimes_and_the_shared_acknowledgement() {
    let id = reference_board_id();
    let mut s = transfer_with_tag(id, |o| o.after_reset = AfterReset::Boot);
    let tones = expected(id);
    let ids = profile::expected(id).ids();
    s.run(3000);
    compare(&s, 0, tones.boot);
    expect(&mut s, Some((ids.power, "true")), tones.power_on);
    expect(&mut s, Some((ids.mode, "1")), tones.mode);
    expect(&mut s, Some((ids.mode, "1")), &[]);
    expect(&mut s, Some((ids.lock, "true")), tones.locked);
    expect(&mut s, Some((ids.power, "false")), tones.power_off);
    s.b.set_guard(true);
    expect(&mut s, None, tones.opened);
    s.b.set_guard(false);
    expect(&mut s, None, tones.closed);
    expect(&mut s, Some((ids.sound, "false")), &[]);
    expect(&mut s, Some((ids.power, "true")), &[]);
    expect(&mut s, Some((ids.lock, "false")), tones.muted_lock);
    // A hard fault during a note must silence the output immediately.
    s.change(ids.sound.0, ids.sound.1, "true");
    s.run(500);
    if tones.power_off.is_empty() {
        s.b.set_guard(true);
    } else {
        s.b.host
            .queue
            .push_back("down set_properties 2 1 false".into());
    }
    let mut waited = 0;
    while !s.b.buzzer.borrow().toggling() {
        assert!(waited < 500, "no tone");
        s.run(10);
        waited += 10;
    }
    s.fault();
    s.run(5);
    assert!(!s.b.buzzer.borrow().toggling());
}
