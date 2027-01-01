//! Poll cadence in quiet intervals of the pinned factory UART scenario.
use super::{Check, Phases, Profile, RADIO_STEP_MS};
use std::ops::{Range, RangeInclusive};

// Across the pinned traces, interleaved traffic adds up to one 100 ms
// transmission slot per line, plus one radio pump when rounded on the wire.
// The Elite's 360 ms gap with one interleaved line is the longest such slot
// relative to its 240 ms quiet bound. Apply rounding once per poll gap.
const INTERLEAVED_LINE_MS: u64 = 100;

pub(crate) struct Cadence {
    interval_ms: u64,
    observed_ms: RangeInclusive<u64>,
}

impl Cadence {
    pub(crate) const fn fixed(ms: u64) -> Self {
        Self::sampled(ms, ms..=ms)
    }

    pub(crate) const fn sampled(interval_ms: u64, observed_ms: RangeInclusive<u64>) -> Self {
        Self {
            interval_ms,
            observed_ms,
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
                eprintln!(
                    "poll gap {from}..{to} ordinals {first}..{second} max={} busy={busy_ms}",
                    self.observed_ms.end()
                );
                return Err("poll window has an unaccounted gap");
            }
            if intervening == 0 && *from >= window.start && *to <= window.end {
                quiet.push(to - from);
            }
        }
        Ok(quiet)
    }
}

pub fn check(p: &Profile, side: &str, phases: &Phases, polls: &[(usize, u64)]) -> Check {
    // Sample after the startup burst and after the first ON burst. The
    // experiment first queues that command at 8 s and waits 18 s before
    // asking for a reading. Interleaved traffic starts a new poll interval.
    let active = phases.start.ms;
    for (running, start, end) in [(false, 5000, 7500), (true, active + 5000, active + 17500)] {
        let expected = if running {
            &p.expectations.running_polls
        } else {
            &p.expectations.idle_polls
        };
        let mut intervals = expected.sample(polls, start..end).inspect_err(|reason| {
            eprintln!(
                "{} {side} UART {reason} network={} running={running} window-ms={start}..{end}",
                p.selector, p.network,
            );
        })?;
        if !expected.accepts(&mut intervals) {
            eprintln!(
                "{} {side} UART poll cadence network={} running={running} expected-median-ms={} expected-range-ms={:?} intervals-ms={intervals:?}",
                p.selector, p.network, expected.interval_ms, expected.observed_ms,
            );
            return Err("poll cadence");
        }
    }
    Ok(())
}

/// Decompose the total without publishing a trace. Boundary polls start the
/// next phase. Gaps crossing a boundary are excluded from both histograms.
pub fn summarize(p: &Profile, side: &str, phases: &Phases, polls: &[(usize, u64)]) {
    let boundaries = [
        ("boot", 0),
        ("on", phases.start.ms),
        ("open", phases.open.ms),
        ("closed", phases.close.ms),
        ("restart", phases.restart.ms),
        ("off", phases.stop.ms),
        ("end", phases.end_ms),
    ];
    for edge in boundaries.windows(2) {
        let ((name, begin), (_, end)) = (edge[0], edge[1]);
        let start = polls.partition_point(|&(_, time)| time < begin);
        let stop = polls.partition_point(|&(_, time)| time < end);
        let within = &polls[start..stop];
        let mut quiet = std::collections::BTreeMap::<u64, usize>::new();
        let mut busy = std::collections::BTreeMap::<u64, usize>::new();
        for pair in within.windows(2) {
            let ((a, before), (b, after)) = (pair[0], pair[1]);
            let histogram = if b == a + 1 { &mut quiet } else { &mut busy };
            *histogram.entry(after - before).or_default() += 1;
        }
        let count = within.len();
        let span_ms = end - begin;
        let first = within.first().map(|(_, ms)| ms - begin);
        eprintln!(
            "{} {side} POLLS network={} phase={name} span_ms={span_ms} count={count} first_ms={first:?} quiet_ms={quiet:?} busy_ms={busy:?}",
            p.selector,p.network
        );
    }
}

#[test]
fn one_correct_interval_cannot_conceal_an_unaccounted_poll_gap() {
    let expected = &Profile::new("mb5").expectations.running_polls;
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
    let expected = &Profile::new("mb5").expectations.running_polls;
    assert!(expected.accepts(&mut [140, 140, 140]));
    assert!(!expected.accepts(&mut [140, 280, 140]));
    assert!(!expected.accepts(&mut [140, 80, 60, 140]));
    assert!(!expected.accepts(&mut []));
}

#[test]
fn a_sampled_poll_period_rejects_fast_drift_and_late_polls() {
    let expected = &Profile::new("meb1").expectations.running_polls;
    assert!(expected.accepts(&mut [200, 220, 220, 240]));
    assert!(!expected.accepts(&mut [200, 200, 200, 220]));
    assert!(!expected.accepts(&mut [220, 220, 260]));
}
