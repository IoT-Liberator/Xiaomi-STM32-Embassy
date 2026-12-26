//! An exception applies only to a rigorously confirmed reference failure.
//! This module is never consulted for candidate assertions.
use crate::scenarios::{self, Case};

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
fn fingerprint(pin: Pin, prefix: &[Case]) -> Result<String, &'static str> {
    let mut bytes = b"smartmi-uart-v1".to_vec();
    let mut append = |field: &str| {
        bytes.extend_from_slice(&(field.len() as u64).to_le_bytes());
        bytes.extend_from_slice(field.as_bytes());
    };
    for line in pin.identity() {
        append(&line);
    }
    for case in prefix {
        append(case.name);
        append(case.command);
        append(case.expected);
    }
    crate::digest(&bytes)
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
    prefix: &[Case],
    matches: bool,
    strict_errors: usize,
    signature: &str,
    exceptions: &[Exception],
) -> Outcome {
    if strict_errors != 0 {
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
                && fingerprint(pin, prefix).is_ok_and(|hash| hash == e.prefix_sha256)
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
            for script in scripts(selector) {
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
            let cases = scripts(e.pin.selector)
                .into_iter()
                .find(|script| script.iter().any(|case| case.name == e.scenario))
                .expect("missing exception scenario");
            let index = cases.iter().position(|c| c.name == e.scenario).unwrap();
            assert_eq!(
                fingerprint(e.pin, &cases[..=index]).unwrap(),
                e.prefix_sha256
            );
            assert!(e.signature.len() == 64 && e.signature.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(!e.reproduction.is_empty() && !e.evidence.is_empty() && !e.reason.is_empty());
        }
    }

    #[test]
    fn exceptions_never_cover_a_new_signature_revision_or_emulator_gap() {
        let pin = Pin::find(3).unwrap();
        let other = Pin::find(8).unwrap();
        let prefix = &scripts(3)[0][..=2];
        let hash = fingerprint(pin, prefix).unwrap();
        let known = [Exception {
            pin,
            scenario: prefix[2].name,
            prefix_sha256: &hash,
            signature: "known",
            reproduction: "test",
            evidence: "synthetic",
            reason: "exercise adjudication",
        }];
        let verdict = |script: &[Case]| classify(pin, script, false, 0, "known", &known);
        assert_eq!(verdict(prefix), Outcome::Expected);
        assert_eq!(
            classify(pin, prefix, true, 0, "fixed", &known),
            Outcome::Stale
        );
        assert_eq!(
            classify(pin, prefix, false, 0, "changed", &known),
            Outcome::Unexpected
        );
        assert_eq!(
            classify(other, prefix, false, 0, "known", &known),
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
                classify(pin, prefix, same, 1, "known", &known),
                Outcome::Uncertain
            );
        }
    }
}
