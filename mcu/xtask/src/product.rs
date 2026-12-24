//! Each emulator ELF has a separate Cargo feature graph and address map.
use crate::{
    Task,
    cargo::{self, CargoOpts},
    sim, size,
};
use anyhow::{Context, Result, bail, ensure};
use object::{Object, ObjectSection, ObjectSymbol};
use slot_image::product::Target;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn build(t: Target, release: bool, opts: CargoOpts) -> Result<PathBuf> {
    build_as(t, t.id(), release, opts)
}

fn build_as(t: Target, features: &str, release: bool, opts: CargoOpts) -> Result<PathBuf> {
    let dir = if features == t.id() {
        format!("target/sim-{features}")
    } else {
        format!("target/sim-{}-{features}", t.id())
    };
    let mut args = vec![
        "build",
        "-p",
        "app-purifier",
        "--target",
        cargo::TARGET,
        "--no-default-features",
        "--features",
        features,
        "--target-dir",
        &dir,
    ];
    if release {
        args.push("--release")
    }
    cargo::run(&args, opts)?;
    Ok(cargo::root()?
        .join(dir)
        .join(cargo::TARGET)
        .join(if release { "release" } else { "debug" })
        .join("app-purifier"))
}

fn audit(t: Target, bytes: &[u8], budget: Option<u32>) -> Result<()> {
    let file = object::File::parse(bytes)?;
    let table = file
        .section_by_name(".vector_table")
        .context("missing vector table")?;
    let external = if t == Target::Meb1 { 97 } else { 60 };
    ensure!(
        table.address() == t.base() as u64 && table.size() == 4 * (16 + external),
        "wrong vector layout for {}",
        t.id()
    );
    // mb5 and vb4 have identical transport formats. Check the linked product
    // marker before extracting segments, where that distinction would be lost.
    let id = file
        .symbol_by_name("PURIFIER_MODEL")
        .context("missing product marker")?;
    let section = file.section_by_index(id.section_index().context("missing product section")?)?;
    ensure!(
        section.data_range(id.address(), id.size())? == Some(t.id().as_bytes()),
        "ELF was linked for another model"
    );
    let region = board_3h::flash_map::Region {
        start: t.base(),
        len: t.payload_limit() as u32,
    };
    let report = size::check(
        size::flash_usage(bytes)?,
        budget.map(|v| u64::from(v) * 1024),
        &region,
    )?;
    let mut static_ram = 0u64;
    for section in file.sections() {
        if matches!(section.name()?, ".data" | ".bss" | ".uninit") {
            let addr = section.address();
            ensure!(
                addr >= 0x20000000
                    && addr + section.size() <= 0x20000000 + u64::from(t.ram_bytes()),
                "RAM outside the simulation map"
            );
            static_ram += section.size();
        }
    }
    let raw = table.data()?;
    for (idx, word) in raw.as_chunks::<4>().0.iter().enumerate().skip(1) {
        let addr = u32::from_le_bytes(*word);
        ensure!(
            addr == 0 || addr & 1 == 1 && region.contains(addr & !1, 2),
            "invalid handler in vector {idx}"
        );
    }
    let reset = u32::from_le_bytes(raw[4..8].try_into()?);
    ensure!(
        reset & 1 == 1 && (reset & !1) as u64 == file.entry() & !1,
        "incorrect reset entry"
    );
    println!(
        "{} vectors={:#010x} external={} flash={} static_ram={}",
        t.id(),
        t.base(),
        external,
        report.total,
        static_ram
    );
    Ok(())
}

/// The linked image can hand over to the original loader.
fn hands_over(bytes: &[u8]) -> Result<()> {
    ensure!(
        object::File::parse(bytes)?
            .symbol_by_name(HANDS_OVER)
            .is_some(),
        "built without the stock-loader feature: only SWD could replace it on a unit"
    );
    Ok(())
}
const HANDS_OVER: &str = "PURIFIER_HANDS_OVER";

fn from_segments(t: Target, segments: &[(u32, &[u8])]) -> Result<Vec<u8>> {
    let mut parts: Vec<_> = segments
        .iter()
        .copied()
        .filter(|(_, s)| !s.is_empty())
        .collect();
    parts.sort_by_key(|p| p.0);
    ensure!(
        parts.first().is_some_and(|p| p.0 == t.base()),
        "wrong vector base"
    );
    let mut end = t.base();
    for &(address, bytes) in &parts {
        ensure!(address >= end, "overlapping segments");
        end = address
            .checked_add(u32::try_from(bytes.len())?)
            .context("address overflow")?;
    }
    let used = (end - t.base()) as usize;
    let mut image = vec![0xff; t.transfer_len(used)?];
    for &(address, bytes) in &parts {
        let at = t.vector_offset() + (address - t.base()) as usize;
        image[at..at + bytes.len()].copy_from_slice(bytes);
    }
    t.seal(&mut image, used)?;
    let vectors = t.verify(&image)?;
    let reset = u32::from_le_bytes(vectors[4..8].try_into()?) & !1;
    ensure!(
        parts
            .iter()
            .any(|(start, data)| (*start..start + data.len() as u32).contains(&reset)),
        "reset into padding"
    );
    Ok(image)
}

fn verify(t: Target, path: &Path) -> Result<()> {
    let bytes = fs::read(path)?;
    let body = t.verify(&bytes)?;
    println!(
        "{} transfer={} executable region={} vector offset={} base={:#010x} CRC={:#010x}",
        t.id(),
        bytes.len(),
        body.len(),
        t.vector_offset(),
        t.base(),
        u32::from_le_bytes(bytes[bytes.len() - 4..].try_into()?)
    );
    Ok(())
}

pub fn run(t: Target, command: Task, opts: CargoOpts) -> Result<()> {
    match command {
        Task::Build { release, .. } => {
            let elf = build(t, release, opts)?;
            audit(t, &fs::read(&elf)?, None)?;
            println!("emulator ELF: {}", elf.display());
        }
        Task::Size { budget_kib } => audit(t, &fs::read(build(t, true, opts)?)?, budget_kib)?,
        Task::Faults => audit(t, &fs::read(build(t, true, opts)?)?, None)?,
        Task::Pack { elf, out, unit } => {
            ensure!(!unit || t == Target::Vb4, "--unit is for --board vb4");
            let path = match elf {
                Some(p) => p,
                None if unit => build_as(t, "stock-loader", true, opts)?,
                None => build(t, true, opts)?,
            };
            let bytes = fs::read(path)?;
            audit(t, &bytes, None)?;
            if unit {
                hands_over(&bytes)?;
            }
            let image = from_segments(t, &crate::pack::segments(&bytes)?)?;
            let out = out.unwrap_or(cargo::root()?.join(format!(
                "target/pack/{}.{}.bin",
                t.id(),
                if unit { "unit" } else { "sim" }
            )));
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&out, image)?;
            verify(t, &out)?;
            let kind = if unit { "unit" } else { "emulator" };
            println!("{kind} transfer: {}", out.display());
        }
        Task::Verify { image } => verify(t, &image)?,
        Task::Sim { transfer, args } => {
            let elf = build(t, true, opts)?;
            let bytes = fs::read(&elf)?;
            audit(t, &bytes, None)?;
            let built = from_segments(t, &crate::pack::segments(&bytes)?)?;
            let transfer = if let Some(path) = transfer {
                let received = fs::read(path)?;
                ensure!(received == built, "transfer differs from selected firmware");
                received
            } else {
                built
            };
            let loader = (t == Target::Vb4)
                .then(|| build_as(t, "stock-loader", true, opts))
                .transpose()?;
            sim::product(&elf, t.id(), &transfer, loader.as_deref(), &args)?;
        }
        Task::Lint => cargo::run(
            &[
                "clippy",
                "-p",
                "app-purifier",
                "--target",
                cargo::TARGET,
                "--no-default-features",
                "--features",
                t.id(),
                "--",
                "-D",
                "warnings",
            ],
            opts,
        )?,
        _ => bail!(
            "use check-board, build, size, faults, pack, verify, lint or sim with --board {}",
            t.id()
        ),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_execution_bytes_go_inside_the_envelope() {
        for t in [Target::Meb1, Target::Mb5, Target::Vb4, Target::Za1] {
            let mut v = [0u8; 8];
            v[..4].copy_from_slice(&0x20001000u32.to_le_bytes());
            v[4..].copy_from_slice(&(t.base() + 17).to_le_bytes());
            let segments = [(t.base() + 16, &[0x01, 0x02][..]), (t.base(), &v)];
            let image = from_segments(t, &segments).unwrap();
            let body = t.verify(&image).unwrap();
            assert_eq!(body[..8], v);
            assert_eq!(body[8..16], [0xff; 8]);
            assert_eq!(body[16..18], [1, 2]);
            assert!(from_segments(t, &[(t.base(), &v), (t.base() + 32, &[1])]).is_err());
            assert!(from_segments(t, &[(t.base(), &v), (t.base() + 4, &[1])]).is_err());
            assert!(from_segments(t, &[(0x0800c200, &v)]).is_err());
        }
    }
}
