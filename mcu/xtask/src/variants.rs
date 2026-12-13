//! Test variants of `app-3h` never reach hardware.
//!
//! `apps/app-3h/build.rs` marks a build that carries a `mutant-*` or `sim-*` feature, and
//! `main.rs` refuses such a build without `sim`. This module checks both halves: every feature of
//! the app is either a production feature or carries one of those prefixes, and a hardware build
//! with a variant really fails.

use anyhow::{Context, Result, bail};

/// Features that may reach hardware.
const PRODUCTION: [&str; 5] = ["default", "rtt", "sim", "placeholder-pins", "fan-brake"];
/// Prefixes of the test variants covered by the guard.
const VARIANT_PREFIXES: [&str; 2] = ["mutant-", "sim-"];

/// Feature names of the `[features]` table of a manifest.
fn features(manifest: &str) -> Vec<&str> {
    manifest
        .lines()
        .skip_while(|l| l.trim() != "[features]")
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .filter_map(|l| l.split_once('=').map(|(k, _)| k.trim()))
        .filter(|k| !k.is_empty() && !k.starts_with('#'))
        .collect()
}

/// Whether the guard covers `feature`.
fn is_variant(feature: &str) -> bool {
    VARIANT_PREFIXES.iter().any(|p| feature.starts_with(p))
}

/// Features of `manifest` that are neither production nor covered by the guard.
fn uncovered(manifest: &str) -> Vec<&str> {
    features(manifest)
        .into_iter()
        .filter(|f| !PRODUCTION.contains(f) && !is_variant(f))
        .collect()
}

/// Every variant of `manifest`.
fn variants(manifest: &str) -> Vec<&str> {
    features(manifest)
        .into_iter()
        .filter(|f| is_variant(f))
        .collect()
}

/// Check the manifest and build one mutant and one simulation variant for hardware, which must
/// fail with the guard's message.
pub fn check(opts: crate::cargo::CargoOpts) -> Result<()> {
    let path = crate::cargo::root()?.join("apps/app-3h/Cargo.toml");
    let manifest =
        std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let bad = uncovered(&manifest);
    if !bad.is_empty() {
        bail!(
            "app-3h features {bad:?} are neither production ({PRODUCTION:?}) nor named {VARIANT_PREFIXES:?}"
        );
    }
    let all = variants(&manifest);
    for variant in [
        all.iter().find(|f| f.starts_with("mutant-")),
        all.iter().find(|f| f.starts_with("sim-")),
    ]
    .into_iter()
    .flatten()
    {
        // Placeholder pins only where the app still has them.
        let pins = if features(&manifest).contains(&"placeholder-pins") {
            "placeholder-pins,"
        } else {
            ""
        };
        let selected = format!("rtt,{pins}{variant}");
        crate::cargo::must_fail(
            &[
                "check",
                "-p",
                "app-3h",
                "--target",
                crate::cargo::TARGET,
                "--no-default-features",
                "--features",
                &selected,
            ],
            "simulation variants and mutants require sim",
            opts,
        )
        .with_context(|| format!("hardware build with {variant}"))?;
        println!("guard rejects a hardware build with {variant}");
    }
    println!("{} test variants of app-3h covered by the guard", all.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = include_str!("../../apps/app-3h/Cargo.toml");

    #[test]
    fn every_app_feature_is_production_or_a_guarded_variant() {
        assert_eq!(uncovered(APP), Vec::<&str>::new());
    }

    #[test]
    fn the_variants_missed_by_the_old_list_are_covered() {
        let all = variants(APP);
        for f in [
            "mutant-beep-ignores-setting",
            "mutant-beep-update-keeps-tone",
            "mutant-fault-keeps-buzzer",
            "mutant-beep-identify-never-ends",
        ] {
            assert!(all.contains(&f), "{f}");
        }
    }

    #[test]
    fn a_feature_without_a_prefix_is_reported() {
        let manifest = "[package]\nname = \"x\"\n[features]\nrtt = []\nbroken-door = []\nmutant-a = []\n[dependencies]\nfoo = \"1\"\n";
        assert_eq!(uncovered(manifest), ["broken-door"]);
        assert_eq!(variants(manifest), ["mutant-a"]);
    }

    #[test]
    fn the_prefix_rule_matches_build_rs() {
        // build.rs tests the CARGO_FEATURE_ names, where `-` becomes `_` and letters are upper case.
        for f in variants(APP) {
            let env = f.to_uppercase().replace('-', "_");
            assert!(env.starts_with("MUTANT_") || env.starts_with("SIM_"), "{f}");
        }
    }
}
