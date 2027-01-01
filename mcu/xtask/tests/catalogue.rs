//! Exercise the machine-readable inputs consumed by the two public workflows
//! and the selector streams used by local trials.
use purifier_profiles::Target;
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn catalogue() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
    command.arg("catalogue");
    command
}

fn successful(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn build_rows_pair_every_selector_with_its_own_release_elf() {
    let raw = successful(catalogue().output().unwrap());
    assert_eq!(raw.lines().count(), 1);
    let rows: Vec<Value> = serde_json::from_str(&raw).unwrap();
    assert_eq!(rows.len(), Target::all().count());
    for (row, product) in rows.iter().zip(Target::all()) {
        let id = product.id();
        let triple = product.processor().architecture.target();
        assert_eq!(row["selector"], id);
        assert_eq!(row["target"], triple);
        assert_eq!(row["elf"], format!("target/{id}/{triple}/release/purifier"));
        assert!(row.get("candidate_uart").is_none());
    }
}

#[test]
fn trial_lists_partition_the_same_builds_by_the_physical_adapter() {
    let selectors = |args: &[&str]| {
        successful(catalogue().arg("--selectors").args(args).output().unwrap())
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let ids = Target::all().map(Target::id).collect::<Vec<_>>();
    assert_eq!(selectors(&[]), ids);
    for (name, buffered) in [("buffered", true), ("polled", false)] {
        let expected = Target::all()
            .filter(|t| t.buffered().is_some() == buffered)
            .map(Target::id)
            .collect::<Vec<_>>();
        assert_eq!(selectors(&["--adapter", name]), expected);
    }
}

#[test]
fn comparison_metadata_never_changes_the_simulation_matrix() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sim/comparison/purifiers.txt");
    let pins = fs::read_to_string(&path).unwrap();
    let raw = successful(catalogue().arg("--comparison").arg(path).output().unwrap());
    let rows: Vec<Value> = serde_json::from_str(&raw).unwrap();
    assert_eq!(rows.len(), Target::all().count());
    for (row, product) in rows.iter().zip(Target::all()) {
        let id = product.id();
        assert_eq!(row["selector"], id);
        let pinned = pins
            .lines()
            .any(|s| s.split_whitespace().next() == Some(id));
        assert_eq!(row["candidate_uart"], pinned, "{id}");
    }
}

#[test]
fn an_unpinned_product_still_runs_but_an_unmatched_or_duplicate_pin_is_an_error() {
    // Keep temporary inventory variants beside the test binary, in the build tree.
    let path = std::env::current_exe()
        .unwrap()
        .with_extension(format!("{}.txt", std::process::id()));
    let compare = |input: &str| {
        fs::write(&path, input).unwrap();
        let output = catalogue().arg("--comparison").arg(&path).output().unwrap();
        fs::remove_file(&path).unwrap();
        output
    };
    let output = compare("# partial inventory\nmb4a\n");
    assert!(String::from_utf8_lossy(&output.stderr).contains("mb4: no independent UART"));
    let rows: Vec<Value> = serde_json::from_str(&successful(output)).unwrap();
    assert_eq!(rows.len(), Target::all().count());
    for row in rows {
        assert_eq!(row["candidate_uart"], row["selector"] == "mb4a");
    }
    for (input, message) in [
        ("mb4\nmb4\n", "duplicate UART comparison for mb4"),
        ("unknown\n", "unknown has no registered purifier"),
    ] {
        let output = compare(input);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains(message));
    }
}
