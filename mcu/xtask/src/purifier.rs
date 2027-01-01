//! Purifier ELF identity, motor cutoff vectors and native transfer checks.
//! See `mcu/loaders/purifier.rs` for the installed extent of each native
//! format, and `pack.rs` for reading ELF load segments.
use crate::{Task, cargo::CargoOpts, pack::NativeImage, size};
use anyhow::{Context, Result, bail, ensure};
use object::{Object, ObjectSection};
use purifier_profiles::{Target, boot::Transfer, memory::MemoryLayout};
use std::{
    fs,
    path::{Path, PathBuf},
};

// Size policy for native-slot applications. The loader owns the physical
// ceiling separately, including the header which is not part of this budget.
const SLOT_BUDGET_KIB: u32 = 200;
const _: () = {
    let slot = purifier_profiles::boot::XIAOMI_NATIVE_SLOT;
    assert!(SLOT_BUDGET_KIB * 1024 + slot.header_bytes() <= slot.application.len);
};

pub(crate) fn audit(t: Target, bytes: &[u8], budget: Option<u32>) -> Result<size::Report> {
    let file = object::File::parse(bytes)?;
    let layout = t.memory();
    let cpu = t.processor();
    crate::elf::check_marker(&file, "PURIFIER_MODEL", t.id().as_bytes())?;
    if t.loader().handoff().is_some() {
        crate::elf::check_marker(
            &file,
            "PURIFIER_HANDS_OVER",
            format!("{} stock-loader", t.id()).as_bytes(),
        )?;
    }
    let table = crate::elf::vectors(&file, layout.runtime, cpu.vector_bytes())?;
    audit_handlers(t, table)?;
    let report = crate::elf::flash(bytes, layout.program, budget)?;
    let ram = ram_usage(&file, layout)?;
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

/// Check the reserved symbols emitted by the selected purifier startup.
pub fn ram_usage(file: &object::File<'_>, layout: MemoryLayout) -> Result<size::RamUsage> {
    let bank = layout.stack_bank;
    let reserved = bank.start - layout.ram.start;
    if reserved != 0 {
        for (name, expected) in [
            ("_ram_vectors", layout.vector_ram.start),
            ("_radio_rx", layout.radio_rx.start),
            ("_motor_latch", layout.motor_latch.start),
            ("_stack_limit", bank.start),
            ("_stack_start", bank.end()),
        ] {
            ensure!(
                size::symbol(file, name)? == expected,
                "{name} disagrees with SRAM reservations"
            );
        }
        let section = file
            .section_by_name(".reserved")
            .context("missing SRAM reservations")?;
        ensure!(
            section.address() == u64::from(layout.ram.start)
                && section.size() == u64::from(reserved)
                && section.kind() == object::SectionKind::UninitializedData,
            "unexpected SRAM reservation extent"
        );
    } else {
        ensure!(
            size::symbol(file, "_stack_end")? == bank.start,
            "incorrect stack lower bound"
        );
        ensure!(
            file.section_by_name(".reserved").is_none(),
            "unexpected SRAM reservations"
        );
    }
    size::ram_usage(file, bank, reserved, layout.retained.len)
}

fn check_faults(t: Target, bytes: &[u8]) -> Result<()> {
    let layout = t.memory();
    if layout.early.len != 0 {
        let resources = t
            .product()
            .resolve_resources()
            .map_err(|error| anyhow::anyhow!("resource conflict on {}: {error:?}", t.id()))?;
        let wiring = resources
            .buffered()
            .context("early vectors require an interrupt adapter")?;
        crate::vectors::check(bytes, wiring.display.map(|dma| dma.irq_name()))?;
        crate::startup::check(bytes, layout)?;
    } else {
        crate::vectors::check_hardfault(&object::File::parse(bytes)?)?;
    }
    Ok(())
}

fn audit_handlers(t: Target, raw: &[u8]) -> Result<()> {
    // The direct-register adapter binds all unused interrupts to its motor
    // stop path. SRAM relocation by itself says nothing about IRQ policy.
    if t.product().board.routing.traps_external_irqs() {
        let vectors = raw.as_chunks::<4>().0;
        let hard_fault = vectors.get(3).context("missing HardFault vector")?;
        for (irq, word) in vectors.iter().skip(16).enumerate() {
            ensure!(
                *word != [0; 4] && word == hard_fault,
                "external IRQ {irq} must use HardFault"
            );
        }
    }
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

/// The current Xiaomi formats each load one contiguous span of internal flash.
pub(crate) fn native_image(t: Target, loads: &[(u32, &[u8])]) -> Result<Vec<u8>> {
    let program = t.memory().program;
    let loads = crate::pack::FlatLoad::new(program, loads)?;
    let used = t.loader().packed_program_len(loads.len()) as usize;
    let mut image = vec![0xff; t.transfer_len(used)?];
    loads.copy_into(&mut image[t.vector_offset()..][..used]);
    t.seal(&mut image, used)?;
    let vectors = t.verify(&image)?;
    loads.check_entry(slot_image::word(vectors, 4) & !1)?;
    Ok(image)
}

/// Verify the selected ELF before extracting and rechecking the native file.
fn pack(t: Target, elf: &Path, out: &Path) -> Result<()> {
    let bytes = fs::read(elf).with_context(|| format!("read {}", elf.display()))?;
    audit(t, &bytes, None)?;
    check_faults(t, &bytes)?;
    let image = native_image(t, &crate::pack::segments(&bytes)?)?;
    crate::pack::write_image(out, &image)?;
    verify(t, out)
}

impl NativeImage for Target {
    fn build(&self, opts: CargoOpts) -> Result<PathBuf> {
        crate::board::build(*self, opts)
    }

    fn filename(&self) -> String {
        crate::board::file(*self)
    }

    fn pack_elf(&self, elf: &Path, out: &Path) -> Result<()> {
        pack(*self, elf, out)
    }
}

pub fn run(t: Target, elf: &Path, command: &Task) -> Result<()> {
    let bytes = fs::read(elf).with_context(|| format!("read {}", elf.display()))?;
    let budget = match command {
        Task::Build | Task::Faults => None,
        Task::Size { budget_kib } => {
            budget_kib.or_else(|| (t.transfer() == Transfer::Slot).then_some(SLOT_BUDGET_KIB))
        }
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

    #[test]
    fn every_external_irq_in_the_remapped_table_must_stop_drive() {
        for t in Target::all().filter(|target| target.polled().is_some()) {
            let stop = (t.base() + 0x101).to_le_bytes();
            let mut table = [[0u8; 4]; 48];
            table[3] = stop;
            table[16..].fill(stop);
            audit_handlers(t, table.as_flattened()).unwrap();
            for idx in 16..48 {
                for bad in [0, t.base() + 0x201] {
                    table[idx] = bad.to_le_bytes();
                    assert!(
                        audit_handlers(t, table.as_flattened()).is_err(),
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
            let image = native_image(t, &segments).unwrap();
            let body = t.verify(&image).unwrap();
            assert_eq!(body[..8], v);
            assert_eq!(body[8..16], [0xff; 8]);
            assert_eq!(body[16..18], [1, 2]);
            assert!(native_image(t, &[(t.base(), &v), (t.base() + 32, &[1])]).is_err());
            assert!(native_image(t, &[(t.base(), &v), (t.base() + 4, &[1])]).is_err());
            assert!(native_image(t, &[(0x0800c200, &v)]).is_err());
        }
    }
}
