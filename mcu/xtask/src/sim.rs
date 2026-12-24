//! The firmware scenarios on CortexSim, run as the Rust tests of sim/cortexsim, and the registered
//! mutants they must reject (mutants.rs).
use crate::mutants::Case;
use anyhow::{Context, Result, bail, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

/// The firmware variants: extra features, target directory, the variable the scenarios read.
const VARIANTS: &[(&str, &str, &str)] = &[
    ("", "target/sim", "SIM_ELF"),
    ("fan-brake", "target/sim-fan-brake", "SIM_BRAKE_ELF"),
    (
        "sim-fault-inject",
        "target/sim-fault-inject",
        "SIM_FAULT_ELF",
    ),
    (
        "sim-fault-inject,fan-brake",
        "target/sim-fan-brake-fault",
        "SIM_BRAKE_FAULT_ELF",
    ),
    (
        "sim-curve-forced",
        "target/sim-curve-forced",
        "SIM_CURVE_ELF",
    ),
    (
        "sim-params-unknown",
        "target/sim-params-unknown",
        "SIM_PARAMS_UNKNOWN_ELF",
    ),
];

/// What the scenarios of another board read (tests/products.rs).
const PRODUCT: [&str; 4] = [
    "SIM_PRODUCT",
    "SIM_PRODUCT_ELF",
    "SIM_PRODUCT_TRANSFER",
    "SIM_PRODUCT_VERSION",
];

fn features(parts: &[&str]) -> String {
    let mut all = vec!["sim"];
    all.extend(parts.iter().filter(|p| !p.is_empty()));
    all.join(",")
}

fn variant(extra: &str) -> Result<&'static (&'static str, &'static str, &'static str)> {
    VARIANTS
        .iter()
        .find(|v| v.0 == extra)
        .with_context(|| format!("no scenario reads the variant `{extra}`"))
}

pub(crate) fn build_variant(
    opts: crate::cargo::CargoOpts,
    features: &str,
    target: &str,
) -> Result<PathBuf> {
    crate::cargo::run(
        &[
            "build",
            "--release",
            "-p",
            crate::board::MB3.app,
            "--target",
            crate::cargo::TARGET,
            "--no-default-features",
            "--features",
            features,
            "--target-dir",
            target,
        ],
        opts,
    )?;
    Ok(crate::cargo::root()?
        .join(target)
        .join(crate::cargo::TARGET)
        .join("release")
        .join(crate::board::MB3.app))
}

/// Each mutant is a full build in its own target directory. A hosted CI runner does not have the
/// disk for all of them at once, so the directory can be dropped once judged.
fn prune(target: &str) -> Result<()> {
    if env::var("XTASK_PRUNE_MUTANT_TARGETS").is_ok_and(|v| v == "1") {
        let dir = crate::cargo::root()?.join(target);
        fs::remove_dir_all(&dir).with_context(|| format!("remove {}", dir.display()))?;
    }
    Ok(())
}

/// Every image variable is cleared first, so that nothing from the caller's environment is judged.
fn command(images: &[(&str, PathBuf)]) -> Result<Command> {
    let mut c = Command::new("cargo");
    c.current_dir(crate::cargo::root()?.join("../sim/cortexsim"))
        .args(["test", "--release", "--locked", "--no-fail-fast"])
        .env("RUST_BACKTRACE", "0");
    // This crate has its own workspace and builds for the host.
    c.env_remove("CARGO_TARGET_DIR").env_remove("RUSTFLAGS");
    for var in VARIANTS.iter().map(|v| v.2).chain(PRODUCT) {
        c.env_remove(var);
    }
    for (var, elf) in images {
        c.env(var, elf);
    }
    Ok(c)
}

/// The scenarios of the Elite, 4, 4 Pro or Smartmi, from the ELF and from the verified transfer.
/// `loader`: the image of the board's scenarios of the original loader's side.
pub fn product(
    elf: &Path,
    id: &str,
    transfer: &[u8],
    loader: Option<&Path>,
    args: &[String],
) -> Result<()> {
    let path = crate::cargo::root()?.join(format!("target/sim-{id}/verified-transfer.bin"));
    fs::write(&path, transfer)?;
    let elf = fs::canonicalize(elf)?;
    let mut run = command(&[])?;
    run.args(["--test", "products"]);
    if let Some(path) = loader {
        run.args(["--test", "pro"])
            .env("SIM_PRODUCT_LOADER_ELF", fs::canonicalize(path)?);
    }
    let out = run
        .args(args)
        .args(["--", id])
        .env("SIM_PRODUCT", id)
        .env("SIM_PRODUCT_ELF", elf)
        .env("SIM_PRODUCT_TRANSFER", &path)
        .env("SIM_PRODUCT_VERSION", env!("CARGO_PKG_VERSION"))
        .output()
        .context("run the CortexSim scenarios")?;
    let text = String::from_utf8_lossy(&out.stdout);
    print!("{text}");
    if !out.status.success() {
        bail!(
            "{id} simulation failed\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    // The board is chosen by name: a wrong one would run nothing and pass.
    ensure!(
        text.contains(&format!("test {id}::board_boots_and_exchanges_miio ... ok")),
        "no {id} scenario ran"
    );
    ensure!(
        loader.is_none() || text.contains(&format!("test {id}_marks_a_good_start ... ok")),
        "no {id} start scenario ran"
    );
    Ok(())
}

pub fn run(opts: crate::cargo::CargoOpts, args: &[String]) -> Result<()> {
    let mut images = Vec::new();
    for (extra, target, var) in VARIANTS {
        images.push((*var, build_variant(opts, &features(&[extra]), target)?));
    }
    let status = command(&images)?
        .env("SIM_REQUIRE_IMAGES", "1")
        .args(args)
        .status()
        .context("run the CortexSim scenarios")?;
    if !status.success() {
        bail!("CortexSim scenarios failed");
    }
    Ok(())
}

pub fn mutants(opts: crate::cargo::CargoOpts, cases: &[Case<'_>]) -> Result<()> {
    let mut checked: Vec<(&str, &str)> = Vec::new();
    // Every case runs, so one wrong verdict does not hide the next.
    let mut wrong: Vec<&str> = Vec::new();
    for case in cases {
        let (_, target, var) = variant(case.extra)?;
        let file = case.suite;
        if !checked.contains(&(file, *var)) {
            let elf = build_variant(opts, &features(&[case.extra]), target)?;
            let out = command(&[(var, elf)])?.args(["--test", file]).output()?;
            if !out.status.success() {
                print!("{}", String::from_utf8_lossy(&out.stdout));
                bail!("baseline {file} scenarios failed; cannot validate mutants");
            }
            checked.push((file, *var));
        }
        let target = format!("target/sim-{}{}", case.mutant, case.suffix);
        let elf = build_variant(opts, &features(&[case.extra, case.mutant]), &target)?;
        let out = command(&[(var, elf)])?.args(["--test", file]).output()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let verdict = if out.status.success() {
            Err(anyhow::anyhow!("no scenario failed"))
        } else {
            verify(&text, case.expected, case.exact)
        };
        match verdict {
            Ok(()) => println!("{} rejected by CortexSim", case.mutant),
            Err(e) => {
                println!("{} NOT rejected: {e:#}\n{text}", case.mutant);
                println!("{}", String::from_utf8_lossy(&out.stderr));
                wrong.push(case.mutant);
            }
        }
        prune(&target)?;
    }
    if !wrong.is_empty() {
        bail!("not rejected, or for another reason: {}", wrong.join(", "));
    }
    Ok(())
}

/// `S1 Door Open ... 50 ms` and `s1_door_open_..._50_ms` are the same scenario.
fn same(a: &str, b: &str) -> bool {
    let plain = |s: &str| -> String {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    plain(a) == plain(b)
}

/// Every named scenario failed, with the message that shows it failed for the reason the mutant
/// gives it; with `exact`, no other scenario failed.
fn verify(output: &str, expected: &[(&str, &str)], exact: bool) -> Result<()> {
    let failed: Vec<&str> = output
        .lines()
        .filter_map(|l| l.strip_prefix("test ")?.strip_suffix(" ... FAILED"))
        .collect();
    for &(scenario, message) in expected {
        let name = failed
            .iter()
            .find(|f| same(f, scenario))
            .with_context(|| format!("scenario {scenario} did not fail"))?;
        let (_, report) = output
            .split_once(&format!("---- {name} stdout ----\n"))
            .with_context(|| format!("no report for {name}"))?;
        let report = report.split("\n---- ").next().unwrap_or(report);
        let report = report.split("\nfailures:\n").next().unwrap_or(report);
        if !report.contains(message) {
            bail!("{scenario} failed for another reason: {report}");
        }
    }
    if exact && failed.len() != expected.len() {
        bail!("unexpected number of failed scenarios: {failed:?}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTPUT: &str = "\nrunning 3 tests\ntest s1_door_open ... FAILED\ntest other ... ok\n\
        test s2_stall ... FAILED\n\nfailures:\n\n---- s1_door_open stdout ----\n\n\
        thread panicked:\nS1: clock still running\n\n---- s2_stall stdout ----\n\n\
        thread panicked:\nS2: stalled\n\n\nfailures:\n    s1_door_open\n    s2_stall\n";

    #[test]
    fn a_scenario_counts_only_with_its_own_message() {
        assert!(verify(OUTPUT, &[("S1 Door Open", "S1: clock")], false).is_ok());
        assert!(verify(OUTPUT, &[("S1 Door Open", "S2: stalled")], false).is_err());
        assert!(verify(OUTPUT, &[("Other", "")], false).is_err());
        assert!(verify(OUTPUT, &[("Missing", "")], false).is_err());
    }

    #[test]
    fn exact_refuses_further_failures() {
        let s1 = ("S1 Door Open", "S1: clock");
        assert!(verify(OUTPUT, &[s1], true).is_err());
        assert!(verify(OUTPUT, &[s1, ("S2 Stall", "S2: stalled")], true).is_ok());
    }

    #[test]
    fn features_and_files() {
        assert_eq!(features(&["", "mutant-x"]), "sim,mutant-x");
        assert_eq!(features(&["a,b", "m"]), "sim,a,b,m");
        assert!(variant("nonsense").is_err());
    }
}
