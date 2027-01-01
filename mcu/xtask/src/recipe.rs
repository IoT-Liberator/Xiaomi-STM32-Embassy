//! Map the selected appliance to the build and image checks it supports.
use crate::{
    Task, board,
    cargo::{self, CargoOpts},
    elf, pack, purifier,
    selection::Product,
};
use anyhow::{Context, Result, ensure};
use object::{Object, ObjectSection, ObjectSymbol};
use purifier_profiles::memory::Region;
use std::{
    fs,
    path::{Path, PathBuf},
};

impl Product {
    pub fn build(self, task: &Task, opts: CargoOpts) -> Result<()> {
        let path = match self {
            Self::Purifier(target) => {
                let path = board::build(target, opts)?;
                purifier::run(target, &path, task)?;
                path
            }
            Self::Fan(spec) => probe(spec.identity.id, task, opts)?,
            Self::Humidifier(spec) => probe(spec.identity.id, task, opts)?,
        };
        println!("{}", path.display());
        Ok(())
    }

    pub fn pack(self, out: Option<PathBuf>, opts: CargoOpts) -> Result<()> {
        pack::pack(self.native()?, out, opts)?;
        Ok(())
    }

    pub fn verify(self, path: &Path) -> Result<()> {
        purifier::verify(self.native()?, path)
    }
}

fn probe(id: &str, task: &Task, opts: CargoOpts) -> Result<PathBuf> {
    ensure!(
        matches!(task, Task::Build | Task::Size { .. }),
        "{id} has a simulation probe, without an installed fault-vector contract"
    );
    const DIR: &str = "../sim/cortexsim/firmware/fan_humidifier";
    const TARGET: &str = "thumbv6m-none-eabi";
    let target_dir = format!("{DIR}/target");
    cargo::run(
        &[
            "build",
            "--manifest-path",
            &format!("{DIR}/Cargo.toml"),
            "--release",
            "--target",
            TARGET,
            "--target-dir",
            &target_dir,
        ],
        opts,
    )?;
    let path = cargo::root()?
        .join(target_dir)
        .join(TARGET)
        .join("release/appliance-probe");
    let bytes = fs::read(&path).with_context(|| format!("read {}", path.display()))?;
    let budget = match task {
        Task::Size { budget_kib } => *budget_kib,
        _ => None,
    };
    let report = audit_probe(&bytes, budget)?;
    println!(
        "{id} simulation-only shared probe: flash={} B, linked span={} B, linker space remaining={} B",
        report.total, report.linked_span, report.free
    );
    Ok(path)
}

fn audit_probe(bytes: &[u8], budget: Option<u32>) -> Result<crate::size::Report> {
    // The test runner supplies both vector tables and a selector mailbox.
    // These are probe boundaries, independent of production loader contracts.
    const PROGRAM: Region = Region::new(0x0800_2100, 56 * 1024 - 256);
    let file = object::File::parse(bytes)?;
    ensure!(
        file.section_by_name(".vector_table").is_none(),
        "the probe relies on simulator-supplied vectors"
    );
    for name in [".data", ".bss"] {
        ensure!(
            file.section_by_name(name)
                .is_none_or(|section| section.size() == 0),
            "the probe has no startup initialization for {name}"
        );
    }
    let parts = pack::segments(bytes)?;
    let loads = pack::FlatLoad::new(PROGRAM, &parts)?;
    let entry = u32::try_from(file.entry())?;
    ensure!(entry & 1 == 1, "probe must enter in Thumb state");
    for name in ["reset", "exception"] {
        let handler = u32::try_from(
            file.symbol_by_name(name)
                .with_context(|| format!("missing probe handler {name}"))?
                .address(),
        )?;
        loads.check_entry(handler & !1)?;
        if name == "reset" {
            ensure!(handler & !1 == entry & !1, "incorrect probe reset entry");
        }
    }
    elf::flash(bytes, PROGRAM, budget)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_families_require_a_native_contract_to_pack_or_verify() {
        let opts = CargoOpts {
            offline: true,
            locked: true,
        };
        for id in ["za3", "za4", "za5", "ca4"] {
            let error = Product::select(id).unwrap().pack(None, opts).unwrap_err();
            assert!(error.to_string().contains("no native firmware contract"));
            let error = Product::select(id)
                .unwrap()
                .verify(Path::new("probe.elf"))
                .unwrap_err();
            assert!(error.to_string().contains("no native firmware contract"));
        }
    }
}
