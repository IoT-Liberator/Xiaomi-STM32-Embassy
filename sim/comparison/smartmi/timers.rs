//! Control runs change one assumption at a time. Only the strict run can
//! supply a verdict. Compare both visible data and counter starts since a
//! timer can start and stop between consecutive radio commands.
use crate::{gaps::Gaps, trace::Trace};
use cortexsim_core::f0::tim::{TimerBus, TimerBusMode};
use std::{collections::BTreeMap, io::Write};

const TIMERS: [u8; 7] = [1, 3, 6, 14, 15, 16, 17];

#[derive(Default)]
pub(super) struct Activity {
    accepted: BTreeMap<u32, (u64, u64)>,
    starts: [u64; TIMERS.len()],
}

impl Activity {
    pub fn capture(bus: &TimerBus) -> Result<Self, &'static str> {
        let mut activity = Self::default();
        for (address, ..) in crate::gaps::TIMER_WORDS {
            let (reads, writes) = bus.counts(address).ok_or("unknown timer experiment")?;
            activity.accepted.insert(address, (reads, writes));
        }
        for (slot, timer) in activity.starts.iter_mut().zip(TIMERS) {
            *slot = bus.counter_starts(timer).ok_or("unknown timer")?;
        }
        Ok(activity)
    }
}

#[derive(Clone, Copy)]
pub(super) enum Experiment {
    All(TimerBusMode),
    Word {
        address: u32,
        name: &'static str,
        value: u32,
    },
}

fn word_controls(gaps: &Gaps) -> impl Iterator<Item = Experiment> + '_ {
    crate::gaps::TIMER_WORDS
        .into_iter()
        .filter_map(|(address, name, value)| {
            gaps.read(name).then_some(Experiment::Word {
                address,
                name,
                value,
            })
        })
}

/// Compare common policies with the strict boot. A single-word probe
/// differs from its zero baseline only at the selected address.
pub(super) fn compare(
    selector: u32,
    first_case: &'static str,
    strict: &Trace,
    mut run: impl FnMut(Experiment) -> Result<Trace, &'static str>,
    output: &mut Vec<u8>,
) -> Result<(), &'static str> {
    use TimerBusMode::{ReadBit0, ReadHigh, ReadZero};
    let zero = Experiment::All(ReadZero);
    let baseline = run(zero)?;
    zero.report(selector, first_case, strict, &baseline, output)?;
    for mode in [ReadBit0, ReadHigh] {
        let experiment = Experiment::All(mode);
        experiment.report(selector, first_case, strict, &run(experiment)?, output)?;
    }
    for experiment in word_controls(&strict.gaps) {
        experiment.report(selector, first_case, &baseline, &run(experiment)?, output)?;
    }
    Ok(())
}

impl Experiment {
    pub fn configure(self, bus: &TimerBus) -> Result<(), &'static str> {
        match self {
            Self::All(mode) => bus.set_mode(mode),
            Self::Word { address, value, .. } => {
                bus.set_mode(TimerBusMode::ReadZero);
                if !bus.set_read_value(address, value) {
                    return Err("unknown timer experiment");
                }
            }
        }
        Ok(())
    }

    fn report(
        self,
        selector: u32,
        first_case: &'static str,
        baseline: &Trace,
        control: &Trace,
        output: &mut Vec<u8>,
    ) -> Result<(), &'static str> {
        let mode = match self {
            Self::All(mode) => format!("{mode:?} baseline=Strict"),
            Self::Word {
                address,
                name,
                value,
            } => {
                let (reads, writes) = control
                    .timers
                    .accepted
                    .get(&address)
                    .ok_or("missing timer probe counts")?;
                let exercised = *reads != 0;
                format!("{name} value={value} baseline=ReadZero probe_reads={reads} probe_zero_writes={writes} exercised={exercised}")
            }
        };
        let time = |ns: Option<u64>| ns.map_or_else(|| "unavailable".to_owned(), |n| n.to_string());
        let skew = time(baseline.max_skew_ns(control));
        let eeprom_skew = time(baseline.eeprom_skew_ns(control));
        let eeprom_attached = control.eeprom.is_some();
        let reference = &baseline.timers;
        let observed = &control.timers;
        let same_starts = reference.starts == observed.starts;
        let reads: u64 = observed.accepted.values().map(|counts| counts.0).sum();
        let zero_writes: u64 = observed.accepted.values().map(|counts| counts.1).sum();
        writeln!(output,
            "selector={selector} first_case={first_case} timer_mode={mode} reads={} zero_writes={} same_uart={} same_eeprom={} max_skew_ns={skew} same_starts={same_starts} eeprom_attached={eeprom_attached} eeprom_skew_ns={eeprom_skew} strict_errors={}",
            reads, zero_writes, baseline.same_uart(control),
            baseline.eeprom == control.eeprom, control.strict_errors
        ).map_err(|_| "result formatting failed")?;
        for (index, timer) in TIMERS.into_iter().enumerate() {
            let original = reference.starts[index];
            let trial = observed.starts[index];
            if original != trial {
                writeln!(output, "selector={selector} first_case={first_case} control={mode} timer=TIM{timer} baseline_starts={original} control_starts={trial}")
                    .map_err(|_| "result formatting failed")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gaps, trace::EepromEvent};
    use cortexsim_core::system::{StrictError, StrictKind};

    #[test]
    fn only_a_read_at_a_modelled_timer_selects_a_word_control() {
        let read = StrictError {
            at: 1,
            addr: 0x4000_1008,
            write: false,
            kind: StrictKind::Unmodelled,
        };
        let observed = gaps::summarize(&[
            read,
            read,
            StrictError {
                addr: 0x4000_2008,
                write: true,
                ..read
            },
            StrictError {
                addr: 0x4001_4408,
                kind: StrictKind::Unmapped,
                ..read
            },
            StrictError {
                addr: 0x4001_4808,
                ..read
            },
        ]);
        let bus = TimerBus::default();
        let mut selected = Vec::new();
        for experiment in word_controls(&observed) {
            experiment.configure(&bus).unwrap();
            if let Experiment::Word { address, value, .. } = experiment {
                selected.push((address, value));
            }
        }
        assert_eq!(selected, [(0x4000_1008, 6), (0x4001_4808, 128)]);
    }

    #[test]
    fn one_word_uses_the_zero_baseline_and_counts_only_its_own_reads() {
        let mut strict = Trace::default();
        strict.transmitted(1, 50);
        strict.gaps = gaps::summarize(&[StrictError {
            at: 1,
            addr: 0x4000_1008,
            write: false,
            kind: StrictKind::Unmodelled,
        }]);
        let mut output = Vec::new();
        compare(
            4,
            "trial",
            &strict,
            |experiment| {
                let mut trace = Trace::default();
                let single = matches!(experiment, Experiment::Word { .. });
                trace.transmitted(1, if single { 105 } else { 100 });
                trace.timers.accepted.insert(0x4000_1008, (0, 0));
                trace.timers.accepted.insert(0x4000_2004, (7, 2));
                Ok(trace)
            },
            &mut output,
        )
        .unwrap();
        let report = String::from_utf8(output).unwrap();
        let mut lines = report.lines();
        let zero = lines.next().unwrap();
        assert!(zero.contains("timer_mode=ReadZero baseline=Strict"));
        assert!(zero.contains("max_skew_ns=50 "));
        let word = lines
            .find(|line| line.contains("timer_mode=TIM6."))
            .unwrap();
        assert!(word.contains(
            "value=6 baseline=ReadZero probe_reads=0 probe_zero_writes=0 exercised=false"
        ));
        assert!(word.contains("reads=7 zero_writes=2 "));
        assert!(word.contains("max_skew_ns=5 "));
    }

    #[test]
    fn matching_uart_can_hide_different_bus_activity_and_timing() {
        let mut baseline = Trace::default();
        let mut trial = Trace::default();
        for (i, b) in b"private\r".iter().copied().enumerate() {
            baseline.transmitted(b, i as u64 * 100);
            trial.transmitted(b, i as u64 * 100 + if i == 1 { 70 } else { 1 });
        }
        baseline.timers.starts[TIMERS.iter().position(|t| *t == 6).unwrap()] = 1;
        baseline.eeprom = Some(vec![EepromEvent::Write(33), EepromEvent::Write(7)]);
        trial.eeprom = Some(vec![EepromEvent::Write(12), EepromEvent::Write(7)]);
        let mut buf = Vec::new();
        Experiment::All(TimerBusMode::ReadHigh)
            .report(9, "test", &baseline, &trial, &mut buf)
            .unwrap();
        let output = String::from_utf8(buf).unwrap();
        assert!(
            output.contains("same_uart=true same_eeprom=false max_skew_ns=70 same_starts=false")
        );
        assert!(output.contains("timer=TIM6 baseline_starts=1 control_starts=0"));
        assert!(!output.contains("private"));
        assert!(!output.contains("33"));
    }

    #[test]
    fn memory_timing_requires_a_complete_matching_event_sequence() {
        let mut original = Trace::default();
        let mut trial = Trace::default();
        assert_eq!(original.eeprom_skew_ns(&trial), None);
        for trace in [&mut original, &mut trial] {
            trace.eeprom = Some(vec![
                EepromEvent::Start { read: true },
                EepromEvent::Read(1),
                EepromEvent::Stop,
            ]);
        }
        original.eeprom_ns = vec![2, 8, 10];
        trial.eeprom_ns = vec![3, 10];
        assert_eq!(original.eeprom_skew_ns(&trial), None);
        trial.eeprom_ns.push(11);
        assert_eq!(original.eeprom_skew_ns(&trial), Some(2));
        trial.eeprom.as_mut().unwrap()[1] = EepromEvent::Read(2);
        assert_eq!(original.eeprom_skew_ns(&trial), None);
    }

    #[test]
    fn never_align_an_empty_truncated_or_interrupted_stream() {
        let mut baseline = Trace::default();
        let mut trial = Trace::default();
        assert_eq!(baseline.max_skew_ns(&trial), None);
        baseline.transmitted(7, 42);
        assert!(!baseline.same_uart(&trial));
        trial.transmitted(7, 47);
        assert_eq!(baseline.max_skew_ns(&trial), Some(5));
        trial.interruptions = 1;
        assert_eq!(baseline.max_skew_ns(&trial), None);
        trial.interruptions = 0;
        baseline.transmitted(9, 60);
        trial.transmitted(8, 60);
        assert_eq!(baseline.max_skew_ns(&trial), None);
    }
}
