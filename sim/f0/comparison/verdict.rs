//! An exception applies only to a rigorously confirmed reference failure.
//! This module is never consulted for candidate assertions.
use crate::scenarios::{self, Case, Fixture};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Pin {
    pub selector: u32,
    pub model: &'static str,
    pub region: &'static str,
    pub version: &'static str,
    pub transfer: &'static str,
    pub payload: &'static str,
}

impl Pin {
    pub fn find(selector: u32) -> Result<Self, &'static str> {
        for row in include_str!("pins.tsv").lines().skip(1) {
            let mut columns = row.split('\t');
            let mut next = || columns.next().ok_or("missing pin field");
            if next()?.parse::<u32>().ok() == Some(selector) {
                return Ok(Self {
                    selector,
                    model: next()?,
                    region: next()?,
                    version: next()?,
                    transfer: next()?,
                    payload: next()?,
                });
            }
        }
        Err("unknown reference")
    }

    pub fn identity(self) -> [String; 3] {
        scenarios::identity(self.selector).map(str::to_owned)
    }
}

/// A command can depend on any earlier SET. Bind an exception to the
/// complete prefix, including the independent oracles. Frame each field so
/// moving a byte across a boundary cannot preserve the fingerprint.
fn fingerprint(pin: Pin, fixture: Fixture, prefix: &[Case]) -> Result<String, &'static str> {
    crate::digest(&scenario_bytes(pin, fixture, prefix))
}

fn scenario_bytes(pin: Pin, fixture: Fixture, prefix: &[Case]) -> Vec<u8> {
    let mut bytes = b"smartmi-uart-v2".to_vec();
    let mut append = |field: &[u8]| {
        bytes.extend_from_slice(&(field.len() as u64).to_le_bytes());
        bytes.extend_from_slice(field);
    };
    append(
        match fixture {
            Fixture::Standard => "standard",
            Fixture::InitializePreferences(_) => "initialize-preferences",
            Fixture::NoEeprom => "absent-eeprom",
            Fixture::Sustained => "locked-sweep",
            Fixture::AfterClimateSample(_) => "first-valid-sht3x",
        }
        .as_bytes(),
    );
    if let Fixture::InitializePreferences(fill) = fixture {
        append(&[fill]);
    }
    if fixture == Fixture::Sustained {
        for ms in [
            scenarios::FIRST_EDGE_MS,
            scenarios::EDGE_MS,
            scenarios::FIRST_STOP_MS,
            scenarios::STOP_PERIOD_MS,
            scenarios::HOLD_MS,
        ] {
            append(&ms.to_le_bytes());
        }
    }
    if let Some(frame) = fixture.sensor_frame(pin.selector) {
        append(&frame);
    }
    for line in pin.identity() {
        append(line.as_bytes());
    }
    for case in prefix {
        append(case.name.as_bytes());
        append(case.command.as_bytes());
        append(case.expected.as_bytes());
    }
    bytes
}

pub struct Exception<'a> {
    pub pin: Pin,
    pub scenario: &'static str,
    pub prefix_sha256: &'a str,
    pub signature: &'static str,
    pub reproduction: &'static str,
    pub evidence: &'static str,
    pub reason: &'static str,
}

// Deliberately empty. Unmodelled registers, synthetic inputs and differences
// without an independent reproduction are not confirmed reference defects.
pub const EXCEPTIONS: &[Exception<'static>] = &[];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Pass,
    Expected,
    Unexpected,
    Uncertain,
    Stale,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Expected => "OEM_EXPECTED_FAIL",
            Self::Unexpected => "OEM_UNEXPECTED_FAIL",
            Self::Uncertain => "EMULATOR_UNCERTAIN",
            Self::Stale => "STALE_OEM_EXCEPTION",
        }
    }
}

pub fn classify(
    pin: Pin,
    fixture: Fixture,
    prefix: &[Case],
    matches: bool,
    uncertain: bool,
    signature: &str,
    exceptions: &[Exception],
) -> Outcome {
    if uncertain {
        return Outcome::Uncertain;
    }
    let Some(case) = prefix.last() else {
        return Outcome::Unexpected;
    };
    let rule = exceptions
        .iter()
        .find(|e| e.pin == pin && e.scenario == case.name);
    match (matches, rule) {
        (true, None) => Outcome::Pass,
        (true, Some(_)) => Outcome::Stale,
        (false, Some(e))
            if e.signature == signature
                && fingerprint(pin, fixture, prefix).is_ok_and(|hash| hash == e.prefix_sha256)
                && !e.reproduction.is_empty()
                && !e.evidence.is_empty()
                && !e.reason.is_empty() =>
        {
            Outcome::Expected
        }
        _ => Outcome::Unexpected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenarios::scripts;

    #[test]
    fn pins_and_exceptions_cannot_outlive_their_scenarios() {
        let mut selectors = std::collections::BTreeSet::new();
        for row in include_str!("pins.tsv").lines().skip(1) {
            let selector = row.split('\t').next().unwrap().parse().unwrap();
            assert!(selectors.insert(selector));
            let pin = Pin::find(selector).unwrap();
            assert_eq!(pin.version.len(), 4);
            let identity = pin.identity();
            assert!(identity.contains(&format!("model {}", pin.model)));
            assert!(identity.contains(&format!("mcu_version {}", pin.version)));
            let mut names = std::collections::BTreeSet::new();
            for &(_, script) in scripts(selector) {
                assert!(!script.is_empty());
                assert!(script.iter().all(|case| names.insert(case.name)));
            }
            for digest in [pin.transfer, pin.payload] {
                assert!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()));
            }
        }
        assert_eq!(selectors, [1, 2, 3, 4, 8, 9].into());
        let mut seen = std::collections::BTreeSet::new();
        for e in EXCEPTIONS {
            assert!(seen.insert((e.pin.selector, e.scenario)));
            assert!(Pin::find(e.pin.selector).unwrap() == e.pin);
            let &(fixture, cases) = scripts(e.pin.selector)
                .iter()
                .find(|(_, script)| script.iter().any(|case| case.name == e.scenario))
                .expect("missing exception scenario");
            let index = cases.iter().position(|c| c.name == e.scenario).unwrap();
            assert_eq!(
                fingerprint(e.pin, fixture, &cases[..=index]).unwrap(),
                e.prefix_sha256
            );
            assert!(e.signature.len() == 64 && e.signature.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(!e.reproduction.is_empty() && !e.evidence.is_empty() && !e.reason.is_empty());
        }
    }

    #[test]
    fn every_za5_fingerprint_contains_the_attached_frame() {
        for selector in [4, 9] {
            let pin = Pin::find(selector).unwrap();
            for &(fixture, script) in scripts(selector) {
                let frame = scenarios::ZA5_FRAME;
                assert_eq!(fixture.sensor_frame(selector), Some(frame));
                assert!(scenario_bytes(pin, fixture, script)
                    .windows(frame.len())
                    .any(|bytes| bytes == frame));
            }
        }
        assert_eq!(Fixture::Standard.sensor_frame(1), None);
        assert_eq!(Fixture::NoEeprom.sensor_frame(2), None);
    }

    #[test]
    fn memory_initialization_is_distinct_from_an_ordinary_cold_start() {
        let pin = Pin::find(1).unwrap();
        let &(fixture, script) = scripts(1)
            .iter()
            .find(|(f, _)| matches!(f, Fixture::InitializePreferences(_)))
            .unwrap();
        let bytes = scenario_bytes(pin, fixture, script);
        assert_ne!(bytes, scenario_bytes(pin, Fixture::Standard, script));
        assert_ne!(
            bytes,
            scenario_bytes(pin, Fixture::InitializePreferences(0xff), script)
        );
    }

    #[test]
    fn a_different_sensor_frame_invalidates_a_scenario_fingerprint() {
        let pin = Pin::find(1).unwrap();
        let &(_, script) = scripts(1)
            .iter()
            .find(|(f, _)| matches!(f, Fixture::AfterClimateSample(_)))
            .unwrap();
        let fingerprint_for =
            |frame| fingerprint(pin, Fixture::AfterClimateSample(frame), script).unwrap();
        let frame = [0x66, 0x66, 0x93, 0x80, 0, 0xa2];
        for i in 0..frame.len() {
            let mut other = frame;
            other[i] ^= 1;
            assert_ne!(fingerprint_for(frame), fingerprint_for(other));
        }
    }

    #[test]
    fn exceptions_never_cover_a_new_signature_revision_or_emulator_gap() {
        let pin = Pin::find(3).unwrap();
        let other = Pin::find(8).unwrap();
        let (fixture, script) = scripts(3)[0];
        let prefix = &script[..=2];
        let hash = fingerprint(pin, fixture, prefix).unwrap();
        let known = [Exception {
            pin,
            scenario: prefix[2].name,
            prefix_sha256: &hash,
            signature: "known",
            reproduction: "test",
            evidence: "synthetic",
            reason: "exercise adjudication",
        }];
        let verdict =
            |script: &[Case]| classify(pin, fixture, script, false, false, "known", &known);
        assert_eq!(verdict(prefix), Outcome::Expected);
        assert_eq!(
            classify(
                pin,
                Fixture::NoEeprom,
                prefix,
                false,
                false,
                "known",
                &known
            ),
            Outcome::Unexpected
        );
        assert_eq!(
            classify(pin, fixture, prefix, true, false, "fixed", &known),
            Outcome::Stale
        );
        assert_eq!(
            classify(pin, fixture, prefix, false, false, "changed", &known),
            Outcome::Unexpected
        );
        assert_eq!(
            classify(other, fixture, prefix, false, false, "known", &known),
            Outcome::Unexpected
        );
        assert_eq!(verdict(&prefix[1..]), Outcome::Unexpected);
        for index in 0..prefix.len() {
            let mut changed = prefix.to_vec();
            changed[index].command = "different";
            assert_eq!(verdict(&changed), Outcome::Unexpected);
            changed[index] = prefix[index];
            changed[index].expected = "different";
            assert_eq!(verdict(&changed), Outcome::Unexpected);
        }
        for same in [false, true] {
            assert_eq!(
                classify(pin, fixture, prefix, same, true, "known", &known),
                Outcome::Uncertain
            );
        }
    }
}
