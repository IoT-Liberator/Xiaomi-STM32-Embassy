//! The registered firmware mutants: the scenario that must reject each one, and how.
use anyhow::{Context, Result, bail};

fn select_names<'a>(only: Option<&str>, valid: &[&'a str]) -> Result<Vec<&'a str>> {
    let Some(names) = only else {
        return Ok(valid.to_vec());
    };
    let mut selected = Vec::new();
    for name in names.split(',') {
        let Some(&found) = valid.iter().find(|&&candidate| candidate == name) else {
            bail!("unknown mutant {name}; valid names: {}", valid.join(", "));
        };
        selected.push(found);
    }
    Ok(selected)
}

// Group by name so a mutant exercised with several firmware variants always
// runs together. Retain registration order to share each suite's baseline.
fn shard_names<'a>(shard: &str, valid: &[&'a str]) -> Result<Vec<&'a str>> {
    let (index, count) = shard
        .split_once('/')
        .context("expected a shard such as 1/4")?;
    let (index, count) = (index.parse::<usize>()?, count.parse::<usize>()?);
    let mut names = Vec::new();
    for &name in valid {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if index == 0 || index > count || count > names.len() {
        bail!("invalid shard {shard} for {} mutant names", names.len());
    }
    let start = names.len() * (index - 1) / count;
    let end = names.len() * index / count;
    Ok(names[start..end].to_vec())
}

type ExpectedTest = (&'static str, &'static str);
/// One mutant in one firmware variant: the scenarios that must reject it, and how.
pub(crate) struct Case<'a> {
    pub mutant: &'a str,
    /// Features besides `sim` and the mutant's.
    pub extra: &'a str,
    pub suffix: &'a str,
    /// The test file of sim/cortexsim.
    pub suite: &'a str,
    /// Scenario and the start of its failure message.
    pub expected: &'a [ExpectedTest],
    /// Nothing but `expected` may fail.
    pub exact: bool,
}
/// The registered mutants that are selected.
pub(crate) fn cases(only: Option<&str>, shard: Option<&str>) -> Result<Vec<Case<'static>>> {
    type MutantCase = (
        &'static str,
        &'static str,
        &'static str,
        &'static [ExpectedTest],
    );
    const CASES: &[MutantCase] = &[
        (
            "mutant-beep-ignores-setting",
            "buzzer",
            "",
            &[(
                "Buzzer Setting Suppresses Chirps But Not Presses",
                "buzzer: chirp despite disabled setting",
            )],
        ),
        (
            "mutant-beep-update-keeps-tone",
            "buzzer",
            "",
            &[(
                "Update Hold Silences The Panel",
                "buzzer: tone during update hold",
            )],
        ),
        (
            "mutant-fault-keeps-buzzer",
            "fault",
            "sim-fault-inject",
            &[("A Fault Silences The Buzzer", "fault: buzzer not silenced")],
        ),
        (
            "mutant-button-no-debounce",
            "keys",
            "",
            &[(
                "A Bounce Shorter Than The Debounce Time Is Ignored",
                "button: bounce reported",
            )],
        ),
        (
            "mutant-button-short-after-long",
            "keys",
            "",
            &[(
                "A Long Press Is Reported While Held And Not Again On Release",
                "button: press after long press",
            )],
        ),
        (
            "mutant-button-held-at-start",
            "keys",
            "",
            &[(
                "A Button Held At Start Reports Nothing For That Press",
                "button: start-up press reported",
            )],
        ),
        (
            "mutant-filter-counts-stopped",
            "filter",
            "",
            &[(
                "A Stopped Fan Does Not Wear The Filter",
                "stopped: advanced while off",
            )],
        ),
        (
            "mutant-filter-flat-wear",
            "filter",
            "",
            &[
                (
                    "Heavy Air Wears At Twice The Rate",
                    "wear: next hour missing",
                ),
                (
                    "Medium Air Wears At One And A Half Times The Rate",
                    "wear: next hour missing",
                ),
            ],
        ),
        (
            "mutant-filter-seed-ignored",
            "filter",
            "",
            &[
                (
                    "Stored Filter Values Are Reported",
                    "seed: stored values missing",
                ),
                (
                    "An Out Of Range Filter Life Falls Back To The Default",
                    "seed: default life missing",
                ),
                (
                    "An Exhausted Filter Reports Zero",
                    "seed: exhausted life missing",
                ),
            ],
        ),
        (
            "mutant-nv-blocks-th",
            "nv",
            "",
            &[(
                "An EEPROM That Never Reads The Same Twice Is A Storage Fault And The Bus Stays In Use",
                "bus: T/RH polling waited for the read-out",
            )],
        ),
        (
            "mutant-nv-no-verify",
            "nv",
            "",
            &[(
                "A Read Glitch Is Caught By The Second Pass",
                "verify: digest of the loaded image differs",
            )],
        ),
        (
            "mutant-nv-marker-ignored",
            "nv",
            "",
            &[(
                "A Blank EEPROM Is Reported As A Storage Fault",
                "nvm: 91:3 bit 5 missing",
            )],
        ),
        (
            "mutant-nv-writes",
            "nv",
            "",
            &[
                (
                    "The Whole EEPROM Is Read Twice And Never Written",
                    "write: the EEPROM was written",
                ),
                (
                    "A Blank EEPROM Is Reported As A Storage Fault",
                    "write: the EEPROM was written",
                ),
                (
                    "A Read Glitch Is Caught By The Second Pass",
                    "write: the EEPROM was written",
                ),
                (
                    "An EEPROM That Never Reads The Same Twice Is A Storage Fault And The Bus Stays In Use",
                    "write: the EEPROM was written",
                ),
            ],
        ),
        (
            "mutant-nv-demand-early",
            "nv",
            "",
            &[(
                "A Stored Off Never Runs The Motor, Even With A Slow Read-Out",
                "nv: the motor ran before or despite the stored Off",
            )],
        ),
        (
            "mutant-nv-fault-dropped",
            "nv",
            "",
            &[(
                "An EEPROM That Never Reads The Same Twice Is A Storage Fault And The Bus Stays In Use",
                "nvm: 91:3 bit 5 missing",
            )],
        ),
        (
            "mutant-update-fan-running",
            "update",
            "",
            &[(
                "Miio Update Fw Stops The Fan Writes Only The Flag And Resets",
                "update: hand-over before standstill",
            )],
        ),
        (
            "mutant-update-skips-flag",
            "update",
            "",
            &[
                (
                    "Miio Update Fw Stops The Fan Writes Only The Flag And Resets",
                    "update: flag byte not programmed",
                ),
                (
                    "The Same Path Works For A Host That Never Probed Service 91",
                    "update: flag byte not programmed",
                ),
            ],
        ),
        (
            "mutant-boot-attempt-never-returns",
            "bootattempt",
            "",
            &[(
                "After Three Unhealthy Attempts Control Returns To The Loader",
                "bootattempt: loader did not regain control",
            )],
        ),
        (
            "mutant-healthy-never-marked",
            "bootattempt",
            "",
            &[
                (
                    "A Fresh Start Counts One Attempt And Marks It Healthy",
                    "bootattempt: healthy mark missing",
                ),
                (
                    "An Earlier Unhealthy Attempt Is Counted",
                    "bootattempt: healthy mark missing",
                ),
            ],
        ),
        (
            "mutant-handoff-not-cleaned",
            "handoff",
            "",
            &[
                (
                    "Firmware Starts Normally From The Stock Hand-Off State",
                    "handoff: fan did not start",
                ),
                (
                    "A Request Arriving Around The Hand-Off Never Reaches A Run-Time Handler",
                    "handoff: fan did not start after a request around the hand-off",
                ),
            ],
        ),
        (
            "mutant-early-irq-not-silenced",
            "handoff",
            "",
            &[(
                "A Request Arriving Around The Hand-Off Never Reaches A Run-Time Handler",
                "handoff: the start-up table did not mask interrupts",
            )],
        ),
        (
            "mutant-door-event-dropped",
            "events",
            "",
            &[(
                "Door Event Is Reported And The Level Follows",
                "event 9 2 missing",
            )],
        ),
        (
            "mutant-door-pulse-dropped",
            "events",
            "",
            &[(
                "A Door Opening Shorter Than The Link Poll Is Still Reported",
                "event 9 2 missing",
            )],
        ),
        (
            "mutant-auto-no-hysteresis",
            "pm",
            "",
            &[(
                "Auto Hysteresis Holds The Step Inside The Band",
                "pm-hysteresis: step left inside the band",
            )],
        ),
        (
            "mutant-th-crc-ignored",
            "climate",
            "",
            &[(
                "Corrupt Frames Are Never Reported",
                "crc: corrupt reading reported",
            )],
        ),
        (
            "mutant-th-stale-ignored",
            "climate",
            "",
            &[(
                "A Silent Sensor Is Reported As No Reading And As A Fault",
                "stale: reading kept after the sensor went silent",
            )],
        ),
        (
            "mutant-th-fault-dropped",
            "climate",
            "",
            &[
                (
                    "A Silent Sensor Is Reported As No Reading And As A Fault",
                    "fault: 91:3 bit 3 is",
                ),
                (
                    "A Sensor That Never Answers Is A Fault From Boot",
                    "fault: 91:3 bit 3 is",
                ),
            ],
        ),
        (
            "mutant-th-no-restart",
            "climate",
            "",
            &[(
                "Measurement Is Restarted After The Sensor Loses Its Mode",
                "restart: readings did not resume",
            )],
        ),
        (
            "mutant-pm-checksum-ignored",
            "pm",
            "",
            &[(
                "Corrupt Frames Are Ignored",
                "checksum: clock changed on corrupt frames",
            )],
        ),
        (
            "mutant-pm-stale-ignored",
            "pm",
            "",
            &[(
                "Sensor Silence Falls Back To The No-Reading Speed",
                "stale: no-reading speed not reached",
            )],
        ),
        (
            "mutant-fault-always-halts",
            "fault",
            "sim-fault-inject",
            &[
                (
                    "Three Faulting Starts End In The Loader Window",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "A Panic Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "An Undefined Instruction Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "An Unexpected Interrupt Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "A Supervisor Panic Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "A Supervisor Stall Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "A Critical Section Stall Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
            ],
        ),
        (
            "mutant-fault-always-resets",
            "fault",
            "sim-fault-inject",
            &[
                (
                    "S3a Panic Stops The Clock And It Stays Stopped",
                    "fault: reset requested after the healthy mark",
                ),
                (
                    "S3a Undefined Instruction Stops The Clock And It Stays Stopped",
                    "fault: reset requested after the healthy mark",
                ),
                (
                    "S3a Unexpected Interrupt Stops The Clock And It Stays Stopped",
                    "fault: reset requested after the healthy mark",
                ),
                (
                    "S3a Panic In The Supervisor Executor Stops The Clock And It Stays Stopped",
                    "fault: reset requested after the healthy mark",
                ),
                (
                    "A Fault With A Damaged Record Halts",
                    "fault: reset requested without a valid record",
                ),
            ],
        ),
        (
            "mutant-fault-keeps-fan",
            "fault",
            "sim-fault-inject",
            &[
                (
                    "S3a Panic Stops The Clock And It Stays Stopped",
                    "fault: handler did not stop the timer",
                ),
                (
                    "S3a Undefined Instruction Stops The Clock And It Stays Stopped",
                    "fault: handler did not stop the timer",
                ),
                (
                    "S3a Unexpected Interrupt Stops The Clock And It Stays Stopped",
                    "fault: handler did not stop the timer",
                ),
                (
                    "S3a HardFault Entry With An Exhausted Stack Stops The Clock",
                    "fault: handler did not stop the timer",
                ),
                (
                    "S3a Panic In The Supervisor Executor Stops The Clock And It Stays Stopped",
                    "fault: handler did not stop the timer",
                ),
            ],
        ),
        (
            "mutant-deadline-ungated",
            "fault",
            "sim-fault-inject",
            &[
                (
                    "Fan Timer Is Gated By The Deadline Timer",
                    "deadline: fan timer is not gated",
                ),
                (
                    "S3b Lost Timer Interrupts Close The Hardware Gate",
                    "deadline: clock did not stop within 50 ms",
                ),
                (
                    "S3b Masked Interrupts Close The Hardware Gate",
                    "deadline: clock did not stop with interrupts masked",
                ),
            ],
        ),
        (
            "mutant-deadline-maskable",
            "fault",
            "sim-fault-inject",
            &[
                (
                    "Only The Supervisor Deadline Is Above The Critical-Section Mask",
                    "priorities: the supervisor deadline is not above the critical-section mask",
                ),
                (
                    "S3b Supervisor Starved By A Critical Section Is Stopped By The Deadline Interrupt",
                    "deadline: the interrupt path did not stop the timer inside a critical section",
                ),
            ],
        ),
        (
            "mutant-deadline-fed-by-tick",
            "fault",
            "sim-fault-inject",
            &[(
                "S3b Stalled Supervisor Is Preempted By The Deadline Interrupt",
                "deadline: clock did not stop after the supervisor stalled",
            )],
        ),
        (
            "mutant-deadline-irq-ignored",
            "fault",
            "sim-fault-inject",
            &[
                (
                    "S3b Lost Supervisor Tick Stops The Clock And Halts",
                    "deadline: the interrupt path did not stop the timer",
                ),
                (
                    "S3b Stalled Supervisor Is Preempted By The Deadline Interrupt",
                    "deadline: the interrupt path did not stop the timer",
                ),
            ],
        ),
        (
            "mutant-door-ignored",
            "safety",
            "",
            &[(
                "S1 Door Open Stops The Clock Within 50 ms",
                "S1: clock still running after door open",
            )],
        ),
        (
            "mutant-stall-ignored",
            "safety",
            "",
            &[(
                "S2 Stall Stops, Retries Are Bounded, Then Latches",
                "S2: stalled clock did not stop",
            )],
        ),
        (
            "mutant-tach-dropped",
            "safety",
            "",
            &[(
                "Healthy Fan Runs For 30 s Without A Stop",
                "healthy: unexpected run episodes",
            )],
        ),
        (
            "mutant-link-loss-stops-fan",
            "link",
            "",
            &[(
                "S4 Host Loss Keeps The Fan Running And The Interlock Alive",
                "S4: ClockHz after host loss",
            )],
        ),
        (
            "mutant-level-unchecked",
            "link",
            "",
            &[("S5 Commands Are Requests", "S5: expected -4005 for level 9")],
        ),
    ];
    let mut expanded: Vec<Case<'static>> = CASES
        .iter()
        .map(|&(mutant, suite, extra, expected)| Case {
            mutant,
            extra,
            suffix: "",
            suite,
            expected,
            exact: false,
        })
        .collect();
    expanded.push(Case {
        mutant: "mutant-brake-not-asserted",
        extra: "fan-brake",
        suffix: "",
        suite: "safety",
        expected: &[
            (
                "S1 Door Open Stops The Clock Then Asserts The Brake Within 50 ms",
                "S1: brake",
            ),
            ("S2 Stall Stop Asserts The Brake", "S2: brake"),
        ],
        exact: true,
    });
    expanded.push(Case {
        mutant: "mutant-brake-not-asserted",
        extra: "sim-fault-inject,fan-brake",
        suffix: "-fault",
        suite: "fault",
        expected: &[
            ("Fault Stop Asserts The Brake", "fault: brake"),
            (
                "S3b Lost Supervisor Tick Stops The Clock And Halts",
                "deadline: brake not asserted by the interrupt path",
            ),
            (
                "S3b Stalled Supervisor Is Preempted By The Deadline Interrupt",
                "deadline: brake not asserted by the interrupt path",
            ),
            (
                "S3b Supervisor Starved By A Critical Section Is Stopped By The Deadline Interrupt",
                "deadline: brake not asserted inside a critical section",
            ),
        ],
        exact: true,
    });
    let valid: Vec<&str> = expanded.iter().map(|case| case.mutant).collect();
    let selected = match shard {
        Some(shard) => shard_names(shard, &valid)?,
        None => select_names(only, &valid)?,
    };
    expanded.retain(|case| selected.contains(&case.mutant));
    Ok(expanded)
}

#[cfg(test)]
mod tests {
    use super::{select_names, shard_names};

    #[test]
    fn shards_cover_every_name_once_and_keep_variants_together() {
        let cases = ["a", "b", "brake", "c", "d", "brake"];
        let left = shard_names("1/2", &cases).unwrap();
        let right = shard_names("2/2", &cases).unwrap();
        assert_eq!(left, ["a", "b"]);
        assert_eq!(right, ["brake", "c", "d"]);
        for name in cases {
            assert_ne!(left.contains(&name), right.contains(&name));
        }
        for bad in ["0/1", "1/0", "1", "2/1", "1/6"] {
            assert!(shard_names(bad, &cases).is_err());
        }
    }

    #[test]
    fn selects_mutants_and_rejects_unknown_names() {
        let valid = ["a", "b", "c"];
        assert_eq!(select_names(None, &valid).unwrap(), valid);
        assert_eq!(select_names(Some("c,a"), &valid).unwrap(), ["c", "a"]);
        assert!(select_names(Some("a,missing"), &valid).is_err());
    }
}
