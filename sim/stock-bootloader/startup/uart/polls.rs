//! Poll cadence in quiet intervals of the pinned factory UART scenario.
use super::{Check, Phases, Profile, RADIO_STEP_MS};
use std::ops::{Range, RangeInclusive};

// Across the pinned traces, interleaved traffic adds up to one 100 ms
// transmission slot per line, plus one radio pump when rounded on the wire.
// The Elite's 360 ms gap with one interleaved line is the longest such slot
// relative to its 240 ms quiet bound. Apply rounding once per poll gap.
const INTERLEAVED_LINE_MS: u64 = 100;

struct Cadence {
    interval_ms: u64,
    observed_ms: RangeInclusive<u64>,
}

impl Cadence {
    fn fixed(ms: u64) -> Self {
        Self {
            interval_ms: ms,
            observed_ms: ms..=ms,
        }
    }

    fn accepts(&self, intervals: &mut [u64]) -> bool {
        intervals.sort_unstable();
        intervals.get(intervals.len() / 2) == Some(&self.interval_ms)
            && intervals
                .iter()
                .all(|ms| self.observed_ms.contains(ms) && ms.is_multiple_of(RADIO_STEP_MS))
    }

    fn sample(&self, polls: &[(usize, u64)], window: Range<u64>) -> Result<Vec<u64>, &'static str> {
        // Include the polls immediately outside the boundaries. An empty
        // stretch at either end still belongs to the coverage calculation.
        let before = polls
            .partition_point(|(_, ms)| *ms <= window.start)
            .checked_sub(1)
            .ok_or("poll window begins without a preceding poll")?;
        let after = polls.partition_point(|(_, ms)| *ms < window.end);
        let covered = polls
            .get(before..=after)
            .ok_or("poll window ends without a following poll")?;
        let mut quiet = Vec::new();
        for pair in covered.windows(2) {
            let [(first, from), (second, to)] = pair else {
                unreachable!();
            };
            let intervening = (second - first - 1) as u64;
            let covered_ms = (*to).min(window.end) - (*from).max(window.start);
            let busy_ms = if intervening == 0 {
                0
            } else {
                intervening * INTERLEAVED_LINE_MS + RADIO_STEP_MS
            };
            if covered_ms > self.observed_ms.end() + busy_ms {
                return Err("poll window has an unaccounted gap");
            }
            if intervening == 0 && *from >= window.start && *to <= window.end {
                quiet.push(to - from);
            }
        }
        Ok(quiet)
    }
}

fn cadence(id: &str, active: bool) -> Cadence {
    match (id, active) {
        ("mb3", _) => Cadence::fixed(180),
        ("mb4", _) => Cadence::fixed(160),
        ("mb4a", _) | ("meb1", false) => Cadence::fixed(200),
        ("mb5" | "vb4", _) => Cadence::fixed(140),
        ("za1", _) => Cadence::fixed(400),
        // The OEM Elite alternates 200 and 220 ms on the sampled link
        // when running. The maximum is 240 ms in this scenario.
        ("meb1", true) => Cadence {
            interval_ms: 220,
            observed_ms: 200..=240,
        },
        // The pinned 4 Lite has 200/220 ms idle spacing. While running,
        // its slower intervals reach 280 ms. Both medians remain 220 ms.
        ("rmb1", active) => Cadence {
            interval_ms: 220,
            observed_ms: 200..=if active { 280 } else { 220 },
        },
        _ => unreachable!("missing factory poll cadence"),
    }
}

pub fn check(p: &Profile, side: &str, phases: &Phases, polls: &[(usize, u64)]) -> Check {
    // Sample after the startup burst and after the first ON burst. The
    // experiment first queues that command at 8 s and waits 18 s before
    // asking for a reading. Interleaved traffic starts a new poll interval.
    let active = phases.start.ms;
    for (running, start, end) in [(false, 5000, 7500), (true, active + 5000, active + 17500)] {
        let expected = cadence(p.id, running);
        let mut intervals = expected.sample(polls, start..end).map_err(|reason| {
            eprintln!(
                "{} {side} UART {reason} network={} running={running} window-ms={start}..{end}",
                p.id, p.network,
            );
            reason
        })?;
        if !expected.accepts(&mut intervals) {
            eprintln!(
                "{} {side} UART poll cadence network={} running={running} expected-median-ms={} expected-range-ms={:?} intervals-ms={intervals:?}",
                p.id, p.network, expected.interval_ms, expected.observed_ms,
            );
            return Err("poll cadence");
        }
    }
    Ok(())
}

#[test]
fn one_correct_interval_cannot_conceal_an_unaccounted_poll_gap() {
    let expected = cadence("mb5", true);
    let during_report = [(0, 0), (1, 140), (3, 380), (4, 520)];
    let mut sampled = expected.sample(&during_report, 0..520).unwrap();
    assert!(expected.accepts(&mut sampled));

    let hidden_gap = [(0, 0), (1, 140), (3, 520)];
    assert_eq!(
        expected.sample(&hidden_gap, 0..520),
        Err("poll window has an unaccounted gap"),
    );

    let missing_start = [(0, 140), (1, 280), (2, 420), (3, 560)];
    assert!(expected.sample(&missing_start, 0..520).is_err());
    let missing_end = [(0, 0), (1, 140), (2, 280), (3, 420)];
    assert!(expected.sample(&missing_end, 0..520).is_err());
}

#[test]
fn a_fixed_poll_period_rejects_a_missed_or_inserted_poll() {
    let expected = cadence("mb5", true);
    assert!(expected.accepts(&mut [140, 140, 140]));
    assert!(!expected.accepts(&mut [140, 280, 140]));
    assert!(!expected.accepts(&mut [140, 80, 60, 140]));
    assert!(!expected.accepts(&mut []));
}

#[test]
fn a_sampled_poll_period_rejects_fast_drift_and_late_polls() {
    let expected = cadence("meb1", true);
    assert!(expected.accepts(&mut [200, 220, 220, 240]));
    assert!(!expected.accepts(&mut [200, 200, 200, 220]));
    assert!(!expected.accepts(&mut [220, 220, 260]));
}
