//! Confirmed original-firmware defects. Keep the reproducer, supporting evidence
//! and rationale together with the exact signature. Never store private captures.
use super::{oracle::Case, source::Pin};

pub const EXCEPTIONS: &[Exception] = &[];

/// One scalar check on one reference file. Harness failures, unknown registers
/// and malformed replies cannot be excused by this registry.
#[derive(Clone, Copy)]
pub struct Exception {
    pub network: &'static str,
    pub profile: &'static str,
    pub revision: &'static str,
    pub region: &'static str,
    pub version: &'static str,
    pub sha256: &'static str,
    pub scenario: Case,
    pub expected: u32,
    pub observed: u32,
    pub reproduction: &'static str,
    pub evidence: &'static str,
    pub reason: &'static str,
}

impl Exception {
    pub fn applies(&self, pin: &Pin, case: Case) -> bool {
        self.network == pin.network
            && self.profile == pin.profile
            && self.revision == pin.revision
            && self.region == pin.region
            && self.scenario == case
    }
    pub fn matches(&self, pin: &Pin, case: Case) -> bool {
        self.applies(pin, case) && self.version == pin.version && self.sha256 == pin.digest
    }
}

pub fn validate(registry: &[Exception]) {
    for entry in registry {
        assert!(matches!(entry.network, "offline" | "cloud"));
        assert_ne!(entry.expected, entry.observed);
        assert!(entry.version.len() == 4 && entry.version.bytes().all(|b| b.is_ascii_digit()));
        assert!(
            entry.sha256.len() == 64
                && entry
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        for value in [
            entry.profile,
            entry.revision,
            entry.region,
            entry.reproduction,
            entry.evidence,
            entry.reason,
        ] {
            assert!(!value.trim().is_empty());
        }
    }
}

#[test]
fn the_registry_documents_distinct_failures() {
    validate(EXCEPTIONS);
}
