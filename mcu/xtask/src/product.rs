//! Pack and inspect native controller transfers (header or padded program).
use crate::{Task, size};
use anyhow::{Context, Result, bail, ensure};
use object::{Object, ObjectSection, ObjectSymbol};
use purifier_boards::flash_map::Region;
use purifier_models::{Hardware, Target};
use std::{fs, path::Path};

fn audit(t: Target, bytes: &[u8], budget: Option<u32>) -> Result<()> {
    let file = object::File::parse(bytes)?;
    let table = file
        .section_by_name(".vector_table")
        .context("missing vector table")?;
    let external = match t.oled_hardware() {
        Some(Hardware::Meb1) => 97,
        Some(_) => 60,
        None => 32,
    };
    ensure!(
        table.address() == t.base() as u64 && table.size() == 4 * (16 + external),
        "wrong vector layout for {}",
        t.id()
    );
    // mb5 and vb4 have identical transport formats. Check the linked product
    // marker before extracting segments, where that distinction would be lost.
    check_marker(&file, "PURIFIER_MODEL", t.id().as_bytes())?;
    let region = Region {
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
        if matches!(section.name()?, ".data" | ".bss" | ".uninit" | ".reserved") {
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
    audit_handlers(t, region, raw)?;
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

fn audit_handlers(t: Target, region: Region, raw: &[u8]) -> Result<()> {
    let vectors = raw.as_chunks::<4>().0;
    let hard_fault = vectors.get(3).context("missing HardFault vector")?;
    for (idx, word) in vectors.iter().enumerate().skip(1) {
        let addr = u32::from_le_bytes(*word);
        ensure!(
            addr == 0 || addr & 1 == 1 && region.contains(addr & !1, 2),
            "invalid handler in vector {idx}"
        );
        // The polled application has no peripheral handlers. Every external
        // IRQ must enter the same motor stop path, including the final slot.
        if matches!(t, Target::Segments(_)) && idx >= 16 {
            ensure!(
                addr != 0 && word == hard_fault,
                "external IRQ {} must use HardFault",
                idx - 16
            );
        }
    }
    Ok(())
}

/// Check the bytes in the selected ELF section, including the selector.
/// Models sharing a transport format must never share an identity.
fn check_marker(file: &object::File<'_>, name: &str, expected: &[u8]) -> Result<()> {
    let symbol = file
        .symbol_by_name(name)
        .with_context(|| format!("missing {name}"))?;
    let section =
        file.section_by_index(symbol.section_index().context("missing marker section")?)?;
    ensure!(
        section.data_range(symbol.address(), symbol.size())? == Some(expected),
        "ELF was linked for another model or has a damaged {name}"
    );
    Ok(())
}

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
    crate::vectors::check_hardfault(&object::File::parse(&*bytes)?)?;
    if t.oled_hardware().is_some() {
        check_marker(
            &object::File::parse(&*bytes)?,
            "PURIFIER_HANDS_OVER",
            format!("{} stock-loader", t.id()).as_bytes(),
        )?;
    }
    from_segments(t, &crate::pack::segments(&bytes)?)
}

/// Write the transfer of a board.
pub fn pack(t: Target, elf: &Path, out: &Path) -> Result<()> {
    crate::pack::write_image(out, &image(t, elf)?)?;
    verify(t, out)
}

pub fn run(t: Target, elf: &Path, command: &Task) -> Result<()> {
    match command {
        Task::Build => audit(t, &fs::read(elf)?, None),
        Task::Faults => {
            let bytes = fs::read(elf)?;
            audit(t, &bytes, None)?;
            crate::vectors::check_hardfault(&object::File::parse(&*bytes)?)?;
            Ok(())
        }
        Task::Size { budget_kib } => audit(t, &fs::read(elf)?, *budget_kib),
        _ => bail!("not a task of {}", t.id()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_external_irq_on_the_polled_runtime_must_stop_drive() {
        for t in Target::SEGMENTS {
            let region = Region {
                start: t.base(),
                len: t.payload_limit() as u32,
            };
            let stop = (t.base() + 0x101).to_le_bytes();
            let mut table = [[0u8; 4]; 48];
            table[3] = stop;
            table[16..].fill(stop);
            audit_handlers(t, region, table.as_flattened()).unwrap();
            for idx in 16..48 {
                for bad in [0, t.base() + 0x201] {
                    table[idx] = bad.to_le_bytes();
                    assert!(
                        audit_handlers(t, region, table.as_flattened()).is_err(),
                        "{} accepted handler {bad:#x} in vector {idx}",
                        t.id()
                    );
                }
                table[idx] = stop;
            }
        }
    }

    #[test]
    fn only_execution_bytes_go_inside_the_envelope() {
        for t in Target::all().filter(|t| t.transfer() != purifier_models::boot::Transfer::Slot) {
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
