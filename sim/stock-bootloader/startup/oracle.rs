//! Evaluate each side against the same physical or protocol expectation.
//! A known original bug must never change the candidate's verdict.
use super::exceptions::{self, Exception, EXCEPTIONS};
use super::source::Pin;

#[derive(Default)]
pub struct Observation {
    pub version: String,
    pub startup_hz: u32,
    pub startup_starts: u32,
    pub stop_ms: Option<u32>,
    pub resumed_open: bool,
    pub open_starts: u32,
    pub initial_three_hz_ms: u32,
    pub idle_transition_ms: Option<u32>,
    pub power: bool,
    pub pm: u32,
    pub running: u32,
    pub open: u32,
    pub off: bool,
    pub closed: u32,
    pub still_off: bool,
    pub restarts: u32,
    pub normal_off: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Case {
    StartupClockHz,
    StartsBeforeOn,
    ContactStopMs,
    ResumedWhileOpen,
    OpenClockStarts,
    InitialThreeHzMs,
    IdleTransitionMs,
    PowerOn,
    ParticleReading,
    AutoClockHz,
    OpenClockHz,
    OpenPowerOff,
    ClosedClockHz,
    ClosedPowerOff,
    NewStartsAfterClosing,
}

impl Observation {
    fn samples(
        &self,
        auto_hz: u32,
        idle_hz: u32,
        stop_ms: u32,
        idle_ms: u32,
        initial_three_hz_ms: u32,
    ) -> [(Case, u32, u32); 15] {
        use Case::*;
        [
            (StartupClockHz, self.startup_hz, 0),
            (StartsBeforeOn, self.startup_starts, 0),
            (ContactStopMs, self.stop_ms.unwrap_or(1501), stop_ms),
            (
                OpenClockStarts,
                self.open_starts,
                u32::from(idle_hz != 0) + u32::from(initial_three_hz_ms != 0),
            ),
            (
                InitialThreeHzMs,
                self.initial_three_hz_ms,
                initial_three_hz_ms,
            ),
            (
                IdleTransitionMs,
                self.idle_transition_ms.unwrap_or(0),
                idle_ms,
            ),
            (ResumedWhileOpen, u32::from(self.resumed_open), 0),
            (PowerOn, u32::from(self.power), 1),
            (ParticleReading, self.pm, 74),
            (AutoClockHz, self.running, auto_hz),
            (OpenClockHz, self.open, idle_hz),
            (OpenPowerOff, u32::from(self.off), 1),
            (ClosedClockHz, self.closed, idle_hz),
            (ClosedPowerOff, u32::from(self.still_off), 1),
            (NewStartsAfterClosing, self.restarts, 0),
        ]
    }
}

#[derive(Debug, Eq, PartialEq)]
enum Verdict {
    Pass,
    Expected,
    Unexpected,
    Stale,
}

fn original(
    pin: &Pin,
    case: Case,
    observed: u32,
    expected: u32,
    registry: &[Exception],
) -> Verdict {
    let mut matched = registry.iter().filter(|e| e.matches(pin, case));
    let entry = matched.next();
    assert!(matched.next().is_none(), "ambiguous OEM exception");
    match entry {
        Some(_) if observed == expected => Verdict::Stale,
        Some(e) if observed == e.observed && expected == e.expected => Verdict::Expected,
        None if observed == expected && registry.iter().any(|e| e.applies(pin, case)) => {
            Verdict::Stale
        }
        None if observed == expected => Verdict::Pass,
        _ => Verdict::Unexpected,
    }
}

pub fn report(
    pin: &Pin,
    reference: Result<Observation, &'static str>,
    candidate: Result<Observation, &'static str>,
) -> bool {
    compare(pin, reference, candidate, EXCEPTIONS)
}

/// Only these original versions use a nonzero idle clock.
pub fn idle_hz(id: &str, version: &str, original: bool) -> u32 {
    match (original, id, version) {
        (true, "vb4", "0027") | (true, "za1", "0021") => 2,
        _ => 0,
    }
}

fn auto_clock(id: &str) -> u32 {
    match id {
        "mb3" => 97,
        "meb1" => 313,
        "mb5" => 312,
        "vb4" => 262,
        "za1" => 425,
        "mb4" | "mb4a" => 212,
        "rmb1" => 279,
        _ => panic!("missing automatic speed expectation"),
    }
}

fn compare(
    pin: &Pin,
    reference: Result<Observation, &'static str>,
    candidate: Result<Observation, &'static str>,
    registry: &[Exception],
) -> bool {
    exceptions::validate(registry);
    let id = pin.profile;
    let auto_hz = auto_clock(id);
    let online = pin.network == "cloud";
    // First 1 ms sample at idle in this fixed trace. The original loop
    // phase varies by image. This is a regression fingerprint, not a physical limit.
    let original_stop_ms = match id {
        "mb3" => {
            if online {
                1263
            } else {
                1300
            }
        }
        "meb1" => {
            if online {
                508
            } else {
                519
            }
        }
        "mb5" => {
            if online {
                1060
            } else {
                1084
            }
        }
        "vb4" => {
            if online {
                891
            } else {
                955
            }
        }
        "za1" => {
            if online {
                97
            } else {
                87
            }
        }
        "mb4" => {
            if online {
                1048
            } else {
                1027
            }
        }
        "mb4a" => {
            if online {
                386
            } else {
                322
            }
        }
        "rmb1" => {
            if online {
                347
            } else {
                345
            }
        }
        _ => unreachable!(),
    };
    let mut success = true;
    let idle = idle_hz(id, &pin.version, true);
    let idle_ms = match (id, idle) {
        ("vb4", 2) => {
            if online {
                894
            } else {
                958
            }
        }
        ("za1", 2) => {
            if online {
                98
            } else {
                89
            }
        }
        _ => 0,
    };
    // The pinned 4 Lite changes to 3 Hz through a brief zero crossing
    // before stopping. Its final idle frequency is still zero.
    let initial_three_hz_ms = match (id, pin.version.as_str()) {
        ("rmb1", "0058") => {
            if online {
                345
            } else {
                344
            }
        }
        _ => 0,
    };
    match reference {
        Ok(sample) if sample.version == pin.version => {
            eprintln!(
                "{id} version={} sha256={} OEM startup PASS",
                pin.version, pin.digest
            );
            eprintln!(
                "{id} INTENTIONAL_DIFFERENCE ContactStopMs OEM-reference={original_stop_ms} candidate-required=1"
            );
            if let Some(clock) = sample.normal_off {
                if clock != idle {
                    success = false;
                    eprintln!(
                        "{id} OEM_UNEXPECTED_FAIL NormalOffHz expected={idle} observed={clock}"
                    );
                } else if idle != 0 {
                    eprintln!(
                        "{id} INTENTIONAL_DIFFERENCE NormalOffHz OEM={idle} candidate-required=0"
                    );
                }
            } else {
                success = false;
                eprintln!("{id} EMULATOR_UNCERTAIN missing original OFF observation");
            }
            if initial_three_hz_ms != 0 {
                eprintln!(
                    "{id} INTENTIONAL_DIFFERENCE InitialThreeHzMs OEM={initial_three_hz_ms} candidate-required=0"
                );
            }
            for (case, observed, expected) in sample.samples(
                auto_hz,
                idle,
                original_stop_ms,
                idle_ms,
                initial_three_hz_ms,
            ) {
                let status = match original(pin, case, observed, expected, registry) {
                    Verdict::Pass => "PASS",
                    Verdict::Expected => "OEM_EXPECTED_FAIL",
                    Verdict::Stale => {
                        success = false;
                        "STALE_OEM_EXCEPTION"
                    }
                    Verdict::Unexpected => {
                        success = false;
                        "OEM_UNEXPECTED_FAIL"
                    }
                };
                eprintln!("{id} OEM {case:?} {status} expected={expected} observed={observed}");
            }
        }
        Ok(_) => {
            success = false;
            eprintln!("{id} OEM_UNEXPECTED_FAIL version mismatch");
        }
        Err(reason) => {
            success = false;
            let status = if matches!(
                reason,
                "unexpected peripheral or memory access"
                    | "simulation stopped early"
                    | "CortexSim access log saturated"
            ) {
                "EMULATOR_UNCERTAIN"
            } else {
                "OEM_UNEXPECTED_FAIL"
            };
            eprintln!("{id} {status} {reason}");
        }
    }
    success & check_candidate(id, &pin.version, candidate)
}

pub fn check_candidate(
    id: &str,
    version: &str,
    candidate: Result<Observation, &'static str>,
) -> bool {
    let auto_hz = auto_clock(id);
    let mut success = true;
    match candidate {
        Ok(sample) => {
            // The simulated panels must announce the pinned four-digit
            // protocol identity. This field does not identify a released build.
            if firmware_scenarios::segmented_model(id).is_some() && sample.version != version {
                success = false;
                eprintln!("{id} CANDIDATE_FAIL panel version mismatch");
            } else {
                eprintln!("{id} CANDIDATE startup PASS");
            }
            if let Some(clock) = sample.normal_off {
                if clock != 0 {
                    success = false;
                    eprintln!("{id} CANDIDATE_FAIL NormalOffHz expected=0 observed={clock}");
                }
            } else {
                success = false;
                eprintln!("{id} CANDIDATE_FAIL missing OFF observation");
            }
            for (case, observed, expected) in sample.samples(auto_hz, 0, 1, 0, 0) {
                let status = if observed == expected {
                    "PASS"
                } else {
                    success = false;
                    "CANDIDATE_FAIL"
                };
                eprintln!(
                    "{id} CANDIDATE {case:?} {status} expected={expected} observed={observed}"
                );
            }
        }
        Err(reason) => {
            success = false;
            eprintln!("{id} CANDIDATE_FAIL {reason}");
        }
    }
    success
}

#[test]
fn an_exception_matches_one_image_and_failure_only() {
    let mut pin = Pin {
        network: "offline",
        profile: "mb4",
        revision: "a".into(),
        region: "local".into(),
        version: "0006".into(),
        digest: "f".repeat(64),
    };
    let case = Case::ParticleReading;
    let exception = Exception {
        network: "offline",
        profile: "mb4",
        revision: "a",
        region: "local",
        version: "0006",
        sha256: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
        scenario: case,
        expected: 74,
        observed: 20,
        reproduction: "test",
        evidence: "synthetic",
        reason: "example",
    };
    let good = |stop| Observation {
        stop_ms: Some(stop),
        version: pin.version.clone(),
        power: true,
        pm: 74,
        running: 212,
        off: true,
        still_off: true,
        normal_off: Some(0),
        ..Default::default()
    };
    let bad = |stop| Observation {
        pm: 20,
        ..good(stop)
    };
    let no_off = |stop| Observation {
        normal_off: None,
        ..good(stop)
    };
    assert!(!compare(&pin, Ok(no_off(1027)), Ok(good(1)), &[]));
    assert!(!compare(&pin, Ok(good(1027)), Ok(no_off(1)), &[]));
    assert!(compare(&pin, Ok(good(1027)), Ok(good(1)), &[]));
    for candidate in [
        good(1027),
        Observation {
            open_starts: 1,
            ..good(1)
        },
        Observation {
            idle_transition_ms: Some(2),
            ..good(1)
        },
        Observation {
            startup_starts: 1,
            ..good(1)
        },
        Observation {
            resumed_open: true,
            ..good(1)
        },
        Observation {
            stop_ms: None,
            ..good(1)
        },
    ] {
        assert!(!compare(&pin, Ok(good(1027)), Ok(candidate), &[]));
    }
    let wrong = Observation {
        version: "9999".into(),
        ..good(1)
    };
    assert!(!compare(&pin, Ok(good(1027)), Ok(wrong), &[]));
    assert!(compare(&pin, Ok(bad(1027)), Ok(good(1)), &[exception]));
    assert!(!compare(&pin, Ok(bad(1027)), Ok(bad(1)), &[exception]));
    assert!(!compare(&pin, Ok(good(1027)), Ok(good(1)), &[exception]));
    assert!(!compare(&pin, Ok(bad(1027)), Ok(good(1)), &[]));
    let verdict =
        |pin: &Pin, case, observed, expected| original(pin, case, observed, expected, &[exception]);
    assert_eq!(verdict(&pin, case, 20, 74), Verdict::Expected);
    assert_eq!(verdict(&pin, case, 74, 74), Verdict::Stale);
    assert_eq!(verdict(&pin, case, 21, 74), Verdict::Unexpected);
    assert_eq!(verdict(&pin, case, 20, 75), Verdict::Unexpected);
    assert_eq!(
        verdict(&pin, Case::AutoClockHz, 20, 74),
        Verdict::Unexpected
    );
    let mut other = pin.clone();
    other.revision = "b".into();
    assert_eq!(verdict(&other, case, 20, 74), Verdict::Unexpected);
    other = pin.clone();
    other.region = "other".into();
    assert_eq!(verdict(&other, case, 20, 74), Verdict::Unexpected);
    other = pin.clone();
    other.version = "0007".into();
    assert_eq!(verdict(&other, case, 20, 74), Verdict::Unexpected);
    assert_eq!(verdict(&other, case, 74, 74), Verdict::Stale);
    pin.digest.replace_range(0..1, "e");
    assert_eq!(verdict(&pin, case, 20, 74), Verdict::Unexpected);
}

#[test]
fn a_command_error_precedes_a_later_result() {
    let lines = [
        (1, "get_down".into()),
        (2, "error".into()),
        (3, "result 2 1 0".into()),
    ];
    assert_eq!(firmware_scenarios::command_reply(&lines), Some("error"));
}

#[test]
fn the_4_lite_opening_transition_is_exact_and_reference_only() {
    let mut pin = Pin {
        network: "offline",
        profile: "rmb1",
        revision: "rmb1".into(),
        region: "de".into(),
        version: "0058".into(),
        digest: "a".repeat(64),
    };
    let stopped = || Observation {
        stop_ms: Some(1),
        version: "0058".into(),
        power: true,
        pm: 74,
        running: 279,
        off: true,
        still_off: true,
        normal_off: Some(0),
        ..Default::default()
    };
    let reference = || Observation {
        stop_ms: Some(345),
        open_starts: 1,
        initial_three_hz_ms: 344,
        ..stopped()
    };
    let matches = |pin: &Pin, original, candidate| compare(pin, Ok(original), Ok(candidate), &[]);
    assert!(matches(&pin, reference(), stopped()));
    for starts in [0, 2] {
        assert!(!matches(
            &pin,
            Observation {
                open_starts: starts,
                ..reference()
            },
            stopped()
        ));
    }
    for duration in [0, 343, 345] {
        assert!(!matches(
            &pin,
            Observation {
                initial_three_hz_ms: duration,
                ..reference()
            },
            stopped()
        ));
    }
    assert!(!matches(
        &pin,
        reference(),
        Observation {
            open_starts: 1,
            ..stopped()
        }
    ));
    assert!(!matches(
        &pin,
        reference(),
        Observation {
            initial_three_hz_ms: 344,
            ..stopped()
        }
    ));
    pin.version = "0059".into();
    let changed = |sample| Observation {
        version: pin.version.clone(),
        ..sample
    };
    assert!(!matches(&pin, changed(reference()), changed(stopped())));
}
