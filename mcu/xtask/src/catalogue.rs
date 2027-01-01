//! Project the firmware registry into the inputs for CI and local trials.
//! Comparison pins annotate these builds. They never select which products run.
use crate::{board, cargo::Firmware};
use anyhow::{Context, Result, ensure};
use purifier_profiles::Target;
use serde_json::json;
use std::{collections::BTreeSet, fs, path::PathBuf};

#[derive(clap::Args)]
pub struct Options {
    /// Print one selector per line instead of JSON with workspace-relative ELF paths.
    #[arg(long)]
    selectors: bool,
    /// Restrict local trials to one physical I/O adapter.
    #[arg(long, value_parser = ["buffered", "polled"], conflicts_with = "comparison")]
    adapter: Option<String>,
    /// Mark selectors with an independent UART comparison in sim/comparison/purifiers.txt.
    #[arg(long, conflicts_with = "selectors")]
    comparison: Option<PathBuf>,
}

fn adapter(target: Target) -> &'static str {
    match target {
        Target::Buffered(_) => "buffered",
        Target::Polled(_) => "polled",
    }
}

// Only the selector participates in this join. The stock test owns the
// reference version, digest and one-to-one mapping to comparison scenarios.
fn comparison_ids(inventory: &str) -> Result<BTreeSet<&str>> {
    let mut ids = BTreeSet::new();
    for line in inventory.lines() {
        let Some(id) = line.split_whitespace().next() else {
            continue;
        };
        if id.starts_with('#') {
            continue;
        }
        ensure!(ids.insert(id), "duplicate UART comparison for {id}");
        ensure!(
            id.parse::<Target>().is_ok(),
            "UART comparison for {id} has no registered purifier"
        );
    }
    Ok(ids)
}

fn targets(filter: Option<&str>) -> Result<Vec<Target>> {
    let mut ids = BTreeSet::new();
    let mut selected = Vec::new();
    for product in Target::all() {
        let id = product.id();
        // The selector is also a Rust module, a directory and an upload path component.
        ensure!(
            !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "invalid purifier selector {id:?}"
        );
        ensure!(ids.insert(id), "duplicate purifier selector {id}");
        if filter.is_none_or(|wanted| wanted == adapter(product)) {
            selected.push(product);
        }
    }
    ensure!(!selected.is_empty(), "no matching purifier builds");
    Ok(selected)
}

pub fn run(options: Options) -> Result<()> {
    let selected = targets(options.adapter.as_deref())?;
    if options.selectors {
        for product in selected {
            println!("{}", product.id());
        }
        return Ok(());
    }
    let pins = options
        .comparison
        .map(|path| fs::read_to_string(&path).with_context(|| format!("read {}", path.display())))
        .transpose()?;
    let comparisons = pins.as_deref().map(comparison_ids).transpose()?;
    let mut builds = Vec::new();
    for product in selected {
        let id = product.id();
        let target = board::target(product);
        let mut build = json!({
            "selector": id,
            "adapter": adapter(product),
            "target": target,
            "elf": Firmware::elf_path(id, target, board::APP),
        });
        if let Some(ref comparisons) = comparisons {
            let available = comparisons.contains(id);
            if !available {
                eprintln!(
                    "{id}: no independent UART comparison pin. Firmware scenarios and register checks still run."
                );
            }
            build["candidate_uart"] = json!(available);
        }
        builds.push(build);
    }
    println!("{}", serde_json::to_string(&builds)?);
    Ok(())
}
