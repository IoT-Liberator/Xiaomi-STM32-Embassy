//! Purifier ELF identity, motor cutoff vectors and native transfer checks.
use crate::{Task, size};
use anyhow::{Context, Result, bail, ensure};
use object::{Object, ObjectSection, ObjectSymbol};
use purifier_profiles::{Target, boot::Transfer, memory::Region};
use std::{fs, path::Path};

pub(crate) fn audit(t: Target, bytes: &[u8], budget: Option<u32>) -> Result<size::Report> {
    let file = object::File::parse(bytes)?;
    let layout = t.memory();
    let table = file
        .section_by_name(".vector_table")
        .context("missing vector table")?;
    let cpu = t.processor();
    ensure!(
        table.address() == u64::from(layout.runtime.start)
            && table.size() == u64::from(cpu.vector_bytes()),
        "wrong vector layout for {}",
        t.id()
    );
    // Some envelopes are indistinguishable after the symbols are stripped.
    check_marker(&file, "PURIFIER_MODEL", t.id().as_bytes())?;
    if t.loader().handoff().is_some() {
        check_marker(
            &file,
            "PURIFIER_HANDS_OVER",
            format!("{} stock-loader", t.id()).as_bytes(),
        )?;
    }
    let report = size::check(
        size::flash_usage(bytes)?,
        budget.map(|v| u64::from(v) * 1024),
        &layout.program,
    )?;
    let ram = size::ram_usage(&file, layout)?;
    let raw = table.data()?;
    audit_handlers(t, layout.runtime, raw)?;
    let reset = u32::from_le_bytes(raw[4..8].try_into()?);
    ensure!(
        reset & 1 == 1 && (reset & !1) as u64 == file.entry() & !1,
        "incorrect reset entry"
    );
    println!(
        "{} vectors={:#010x} external={} flash={} static_ram={} retained={} stack_capacity={}",
        t.id(),
        layout.runtime.start,
        cpu.external_irqs,
        report.total,
        ram.static_ram,
        ram.retained,
        ram.stack_capacity
    );
    Ok(report)
}

fn check_faults(t: Target, bytes: &[u8]) -> Result<()> {
    let layout = t.memory();
    if layout.early.len != 0 {
        crate::vectors::check(bytes)?;
        crate::startup::check(bytes, layout)?;
    } else {
        crate::vectors::check_hardfault(&object::File::parse(bytes)?)?;
    }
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
        // The direct-register adapter binds all unused interrupts to its motor
        // stop path. SRAM relocation by itself says nothing about IRQ policy.
        if t.product().board.routing.traps_external_irqs() && idx >= 16 {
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

pub fn verify(t: Target, path: &Path) -> Result<()> {
    let bytes = fs::read(path)?;
    let program = t.verify(&bytes)?;
    let crc = match t.transfer() {
        Transfer::Slot => slot_image::word(&bytes, 0),
        _ => slot_image::word(&bytes, bytes.len() - 4),
    };
    println!(
        "{} transfer={} executable region={} vector offset={} base={:#010x} CRC={:#010x}",
        t.id(),
        bytes.len(),
        program.len(),
        t.vector_offset(),
        t.base(),
        crc
    );
    Ok(())
}

/// Verify the selected ELF before extracting and rechecking the native file.
pub fn pack(t: Target, elf: &Path, out: &Path) -> Result<()> {
    let bytes = fs::read(elf).with_context(|| format!("read {}", elf.display()))?;
    audit(t, &bytes, None)?;
    check_faults(t, &bytes)?;
    let image = crate::pack::from_segments(t, &crate::pack::segments(&bytes)?)?;
    crate::pack::write_image(out, &image)?;
    verify(t, out)
}

pub fn run(t: Target, elf: &Path, command: &Task) -> Result<()> {
    let bytes = fs::read(elf).with_context(|| format!("read {}", elf.display()))?;
    let budget = match command {
        Task::Build | Task::Faults => None,
        Task::Size { budget_kib } => budget_kib.or_else(|| {
            (t.transfer() == Transfer::Slot)
                .then_some(purifier_boards::flash_map::APP_SIZE_BUDGET / 1024)
        }),
        _ => bail!("not a task of {}", t.id()),
    };
    let report = audit(t, &bytes, budget)?;
    if matches!(command, Task::Size { .. }) {
        println!("section                  address      bytes");
        for section in report.sections {
            println!(
                "{:<24} {:#010x} {:>8}",
                section.name, section.address, section.size
            );
        }
        println!("{:<24}          {:>8}", "total", report.total);
        println!(
            "linked span={} B, linker space remaining={} B",
            report.linked_span, report.free
        );
    }
    if matches!(command, Task::Faults) {
        check_faults(t, &bytes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::from_segments;

    #[test]
    fn every_external_irq_in_the_remapped_table_must_stop_drive() {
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
        for t in Target::all().filter(|t| t.transfer() != purifier_profiles::boot::Transfer::Slot) {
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
