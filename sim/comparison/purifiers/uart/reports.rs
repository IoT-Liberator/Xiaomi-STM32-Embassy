//! Report grouping and timing in the pinned OEM UART scenario.
use super::{Address, Check, Phases, Profile, Stimulus, RADIO_STEP_MS};
use std::ops::RangeInclusive;

pub struct Packet {
    pub n: usize,
    pub ms: u64,
    pub keys: Vec<Address>,
}

pub(super) struct Report {
    earliest_ms: u64,
    latest_ms: u64,
    since_boot: bool,
    keys: &'static [Address],
    gap_ms: Option<RangeInclusive<u64>>,
}

pub(super) const fn report(earliest_ms: u64, latest_ms: u64, keys: &'static [Address]) -> Report {
    Report {
        earliest_ms,
        latest_ms,
        since_boot: false,
        keys,
        gap_ms: None,
    }
}

impl Report {
    /// Constrain a measured burst independently of its phase relative to the stimulus.
    pub(super) const fn follows(self, earliest_ms: u64, latest_ms: u64) -> Self {
        Self {
            gap_ms: Some(earliest_ms..=latest_ms),
            ..self
        }
    }
}

pub(super) const fn boot_report(
    earliest_ms: u64,
    latest_ms: u64,
    keys: &'static [Address],
) -> Report {
    Report {
        since_boot: true,
        ..report(earliest_ms, latest_ms, keys)
    }
}

pub(crate) struct Plan {
    pub(super) startup: &'static [Report],
    pub(super) power_on: &'static [Report],
    pub(super) contact_open: &'static [Report],
    pub(super) restart: &'static [Report],
    pub(super) power_off: &'static [Report],
}

fn sequence(packets: &[Packet], expected: &[Report], start_ms: u64, safety_stop: bool) -> Check {
    if packets.len() != expected.len() {
        return Err("report packet count");
    }
    let mut previous_ms = None;
    for (packet, report) in packets.iter().zip(expected) {
        if packet.keys != report.keys {
            return Err("report property grouping or order");
        }
        let anchor = if report.since_boot { 0 } else { start_ms };
        // The beginning and end of an interval can round in opposite
        // directions on the sampled UART. The candidate may publish the
        // safety shutdown as soon as the contact opens.
        if packet.ms > anchor + report.latest_ms + RADIO_STEP_MS
            || (!safety_stop && packet.ms + RADIO_STEP_MS < anchor + report.earliest_ms)
        {
            return Err("report timing");
        }
        if let Some(gap) = &report.gap_ms {
            let elapsed = previous_ms
                .and_then(|ms| packet.ms.checked_sub(ms))
                .ok_or("report spacing")?;
            if elapsed > gap.end() + RADIO_STEP_MS || elapsed + RADIO_STEP_MS < *gap.start() {
                return Err("report spacing");
            }
        }
        previous_ms = Some(packet.ms);
    }
    Ok(())
}

pub fn check(p: &Profile, original: bool, phases: &Phases, packets: &[Packet]) -> Check {
    let plan = if p.network == "cloud" {
        &p.expectations.cloud_reports
    } else {
        &p.expectations.offline_reports
    };
    let side = if original { "OEM" } else { "CANDIDATE" };
    let start = Stimulus::default();
    let end = Stimulus {
        line: usize::MAX,
        ms: 0,
    };
    for (name, from, until, expected) in [
        ("startup", start, phases.start, plan.startup),
        ("power on", phases.start, phases.open, plan.power_on),
        ("contact open", phases.open, phases.close, plan.contact_open),
        ("contact closed", phases.close, phases.restart, &[][..]),
        ("restart", phases.restart, phases.stop, plan.restart),
        ("power off", phases.stop, end, plan.power_off),
    ] {
        let first = packets.partition_point(|packet| packet.n < from.line);
        let last = packets.partition_point(|packet| packet.n < until.line);
        let allow_early = !original && name == "contact open";
        if let Err(reason) = sequence(&packets[first..last], expected, from.ms, allow_early) {
            let observed: Vec<_> = packets[first..last]
                .iter()
                .map(|packet| (packet.ms, &packet.keys))
                .collect();
            let expected: Vec<_> = expected
                .iter()
                .map(|packet| {
                    let anchor = if packet.since_boot { 0 } else { from.ms };
                    (
                        anchor + packet.earliest_ms..=anchor + packet.latest_ms,
                        packet.keys,
                        &packet.gap_ms,
                    )
                })
                .collect();
            eprintln!(
                "{} {side} UART {reason} network={} phase={name} expected-at-ms/keys/gap-ms={expected:?} observed-at-ms/keys={observed:?}",
                p.selector, p.network,
            );
            return Err(reason);
        }
    }
    Ok(())
}

#[test]
fn overlapping_stimulus_deadlines_preserve_spacing_within_a_burst() {
    let expected = [
        report(120, 240, &[(2, 1)]),
        report(220, 360, &[(12, 3)]).follows(100, 220),
        report(340, 460, &[(9, 12)]).follows(100, 120),
    ];
    let packets = |times| {
        expected
            .iter()
            .zip(times)
            .enumerate()
            .map(|(n, (report, ms))| Packet {
                n,
                ms,
                keys: report.keys.to_vec(),
            })
            .collect::<Vec<_>>()
    };
    assert!(sequence(&packets([240, 340, 460]), &expected, 0, false).is_ok());
    assert_eq!(
        sequence(&packets([240, 240, 360]), &expected, 0, false),
        Err("report spacing"),
    );
    assert_eq!(
        sequence(&packets([120, 220, 460]), &expected, 0, false),
        Err("report spacing"),
    );
}

#[test]
fn a_report_group_preserves_packet_boundaries_and_field_order() {
    let expected = [
        report(100, 100, &[(2, 1), (2, 4)]),
        report(200, 200, &[(3, 4)]),
    ];
    let packet = |ms, keys| Packet { n: 0, ms, keys };
    let good = || {
        vec![
            packet(900, vec![(2, 1), (2, 4)]),
            packet(1000, vec![(3, 4)]),
        ]
    };
    assert!(sequence(&good(), &expected, 800, false).is_ok());

    let mut missing = good();
    missing.pop();
    assert!(sequence(&missing, &expected, 800, false).is_err());

    let mut extra = good();
    extra.push(packet(1020, vec![(3, 4)]));
    assert!(sequence(&extra, &expected, 800, false).is_err());

    let mut reordered = good();
    reordered[0].keys.reverse();
    assert!(sequence(&reordered, &expected, 800, false).is_err());

    let mut reversed = good();
    reversed.swap(0, 1);
    assert!(sequence(&reversed, &expected, 800, false).is_err());

    let mut split = good();
    split[0].keys.pop();
    split.insert(1, packet(900, vec![(2, 4)]));
    assert!(sequence(&split, &expected, 800, false).is_err());

    let mut merged = good();
    merged[0].keys.push((3, 4));
    merged.pop();
    assert!(sequence(&merged, &expected, 800, false).is_err());

    let mut shifted = good();
    shifted[0].ms -= 2 * RADIO_STEP_MS;
    assert!(sequence(&shifted, &expected, 800, false).is_err());
    assert!(sequence(&shifted, &expected, 800, true).is_ok());

    let mut late = good();
    late[0].ms += 2 * RADIO_STEP_MS;
    assert!(sequence(&late, &expected, 800, false).is_err());
    assert!(sequence(&late, &expected, 800, true).is_err());
}
