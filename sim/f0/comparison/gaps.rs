//! Summarize strict accesses independently of the verdict. Discard addresses
//! at the point of classification so the report can only print public names.
use cortexsim_core::system::StrictError;
use std::collections::BTreeMap;

// RM0360 tables 51, 53 and 58. These offsets are reserved on the
// simulated part even where other timers implement a CR2 or SMCR.
// Each row includes the read pattern used to isolate one word. At the
// two read-only offsets, 0b110 exercises a three-bit trigger comparison.
// Bit seven distinguishes a masked write from a copy on the others.
pub const TIMER_WORDS: [(u32, &str, u32); 5] = [
    (0x4000_1008, "TIM6.reserved08", 6),
    (0x4000_2004, "TIM14.reserved04", 0x80),
    (0x4000_2008, "TIM14.reserved08", 6),
    (0x4001_4408, "TIM16.reserved08", 0x80),
    (0x4001_4808, "TIM17.reserved08", 0x80),
];

fn peripheral(address: u32) -> &'static str {
    match address {
        0x4800_0800 => "GPIOC.MODER",
        0x4002_1018 => "RCC.APB2ENR",
        0x4000_5808 => "I2C2.OAR1",
        0x4000_2844 => "RTC.ALRMASSR",
        _ => TIMER_WORDS
            .iter()
            .find(|(offset, ..)| *offset == address)
            .map_or("OTHER", |(_, label, _)| *label),
    }
}

struct Group {
    count: usize,
    first_instruction: u64,
}

#[derive(Default)]
pub struct Gaps(BTreeMap<(&'static str, &'static str), Group>);

pub fn summarize(errors: &[StrictError]) -> Gaps {
    let mut groups = BTreeMap::new();
    for error in errors {
        let access = if error.write { "write" } else { "read" };
        let name = match error.kind {
            cortexsim_core::system::StrictKind::Unmapped => "OTHER",
            cortexsim_core::system::StrictKind::Unmodelled => peripheral(error.addr),
        };
        let key = (name, access);
        let group = groups.entry(key).or_insert(Group {
            count: 0,
            first_instruction: error.at,
        });
        group.count += 1;
        group.first_instruction = group.first_instruction.min(error.at);
    }
    Gaps(groups)
}

impl Gaps {
    pub fn read(&self, name: &'static str) -> bool {
        self.0.contains_key(&(name, "read"))
    }

    pub fn lines(&self, selector: u32) -> impl Iterator<Item = String> + '_ {
        self.0.iter().map(move |((name, access), group)| {
            format!(
                "selector={selector} peripheral={name} access={access} count={} first_instruction={}",
                group.count, group.first_instruction
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cortexsim_core::system::StrictKind;

    fn error(addr: u32, write: bool, at: u64) -> StrictError {
        StrictError {
            addr,
            write,
            at,
            kind: StrictKind::Unmodelled,
        }
    }

    #[test]
    fn a_clean_run_has_no_diagnostic_lines() {
        assert_eq!(summarize(&[]).lines(1).count(), 0);
        assert_eq!(Gaps::default().lines(1).count(), 0);
    }

    #[test]
    fn reads_and_writes_have_independent_counts_and_first_instructions() {
        let gaps = summarize(&[
            error(0x4000_2004, true, 78),
            error(0x4000_2004, false, 75),
            error(0x4000_2004, true, 76),
            error(0x4000_5808, true, 50),
        ]);
        assert_eq!(
            gaps.lines(8).collect::<Vec<_>>(),
            [
                "selector=8 peripheral=I2C2.OAR1 access=write count=1 first_instruction=50",
                "selector=8 peripheral=TIM14.reserved04 access=read count=1 first_instruction=75",
                "selector=8 peripheral=TIM14.reserved04 access=write count=2 first_instruction=76",
            ]
        );
    }

    #[test]
    fn clock_gate_diagnostics_stay_distinct_from_reserved_timer_words() {
        let gaps = summarize(&[error(0x4002_1018, true, 123)]);
        assert_eq!(
            gaps.lines(2).collect::<Vec<_>>(),
            ["selector=2 peripheral=RCC.APB2ENR access=write count=1 first_instruction=123"]
        );
    }

    #[test]
    fn unknown_addresses_coalesce_without_identifying_the_source() {
        let gaps = summarize(&[
            error(0x4000_200c, false, 0),
            StrictError {
                kind: StrictKind::Unmapped,
                ..error(0xffff_ffff, false, 10)
            },
            error(0x1234_5678, true, 20),
        ]);
        assert_eq!(
            gaps.lines(9).collect::<Vec<_>>(),
            [
                "selector=9 peripheral=OTHER access=read count=2 first_instruction=0",
                "selector=9 peripheral=OTHER access=write count=1 first_instruction=20",
            ]
        );
    }
}
