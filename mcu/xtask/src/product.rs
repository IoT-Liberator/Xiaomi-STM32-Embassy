//! The images of the Elite, 4, 4 Pro and Smartmi.
use crate::{Task, size};
use anyhow::{Context, Result, bail, ensure};
use object::{Object, ObjectSection, ObjectSymbol};
use slot_image::product::{F412_BASE, SHARED_BASE, Target, tag_at};
use std::{fs, path::Path};

const fn f412(t: Target) -> bool {
    matches!(t, Target::Mb3 | Target::Meb1 | Target::Mb5a)
}

/// The program inside the file.
fn program(t: Target) -> &'static str {
    if f412(t) { "f412" } else { "gd32" }
}

/// Where that program has its vector table.
fn vectors(t: Target) -> u32 {
    if f412(t) { F412_BASE } else { SHARED_BASE }
}

fn audit(t: Target, bytes: &[u8], budget: Option<u32>) -> Result<()> {
    let file = object::File::parse(bytes)?;
    let table = file
        .section_by_name(".vector_table")
        .context("missing vector table")?;
    let base = vectors(t);
    let external = if f412(t) { 97 } else { 60 };
    ensure!(
        table.address() == base as u64 && table.size() == 4 * (16 + external),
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
        section.data_range(id.address(), id.size())? == Some(program(t).as_bytes()),
        "ELF was linked for another model"
    );
    let region = board_3h::flash_map::Region {
        start: base,
        len: tag_at(f412(t)) - base,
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
                "RAM outside the map"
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
        base,
        external,
        report.total,
        static_ram
    );
    Ok(())
}

/// The image can hand over to the original loader.
fn hands_over(bytes: &[u8]) -> Result<()> {
    ensure!(
        object::File::parse(bytes)?
            .symbol_by_name(HANDS_OVER)
            .is_some(),
        "no way back to the original loader: only SWD could replace it on a unit"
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

pub fn verify(t: Target, path: &Path) -> Result<()> {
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

/// Check the ELF and put its transfer together.
fn image(t: Target, elf: &Path) -> Result<Vec<u8>> {
    let bytes = fs::read(elf).with_context(|| format!("read {}", elf.display()))?;
    audit(t, &bytes, None)?;
    hands_over(&bytes)?;
    let mut segments = crate::pack::segments(&bytes)?;
    let tag = t.tag();
    segments.push((tag_at(f412(t)), &tag));
    let file = object::File::parse(&bytes[..])?;
    let table = file
        .section_by_name(".vector_table")
        .context("missing vector table")?
        .data()?;
    let mut head = table.to_vec();
    if f412(t) {
        // Interrupts are on when these loaders jump. Until the program has its own
        // table every one only masks them.
        let at = |name: &str| -> Result<u32> {
            let symbol = file
                .symbol_by_name(name)
                .with_context(|| format!("no {name}"))?;
            Ok(symbol.address() as u32 | 1)
        };
        let (reset, mask) = (at("__early_reset")?, at("__early_mask")?);
        for (n, word) in head.as_chunks_mut::<4>().0.iter_mut().enumerate().skip(1) {
            // Not masked but started again: a fault here would come back for ever.
            *word = if n < 11 { reset } else { mask }.to_le_bytes();
        }
    }
    if t.base() != vectors(t) {
        // This loader starts the program from the head of the file.
        segments.push((t.base(), &head));
    }
    from_segments(t, &segments)
}

/// Write the transfer of a board.
pub fn pack(t: Target, elf: &Path, out: &Path) -> Result<()> {
    fs::write(out, image(t, elf)?).with_context(|| format!("write {}", out.display()))?;
    verify(t, out)
}

pub fn run(t: Target, elf: &Path, command: &Task) -> Result<()> {
    match command {
        Task::Build | Task::Faults => audit(t, &fs::read(elf)?, None),
        Task::Size { budget_kib } => audit(t, &fs::read(elf)?, *budget_kib),
        _ => bail!("not a task of {}", t.id()),
    }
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
