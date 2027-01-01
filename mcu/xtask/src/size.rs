//! Measure linked flash sections and check that they fit the selected application region.
use anyhow::{Context, Result, bail, ensure};
use object::{Object, ObjectSection, ObjectSymbol, SectionFlags, read::elf::ProgramHeader};
use purifier_profiles::memory::{MemoryLayout, Region};

#[derive(Debug)]
pub struct Section {
    pub name: String,
    pub address: u64,
    pub size: u64,
}

pub struct Usage {
    pub sections: Vec<Section>,
    segments: Vec<LoadSegment>,
}
#[derive(Debug)]
pub struct Report {
    pub sections: Vec<Section>,
    /// Sum of allocated, file-backed sections used by the size budget.
    pub total: u64,
    /// Byte span consumed in flash, including gaps between load segments.
    pub linked_span: u64,
    /// Word-aligned space still available to the linker before transport padding.
    pub free: u64,
}

#[derive(Debug)]
struct LoadSegment {
    index: usize,
    file_offset: u64,
    file_size: u64,
    load_addr: u64,
}

fn load_address(segments: &[LoadSegment], offset: u64, size: u64) -> Result<u64> {
    let end = offset
        .checked_add(size)
        .context("section file range overflow")?;
    for segment in segments {
        let segment_end = segment
            .file_offset
            .checked_add(segment.file_size)
            .context("segment file range overflow")?;
        if offset >= segment.file_offset && end <= segment_end {
            return segment
                .load_addr
                .checked_add(offset - segment.file_offset)
                .context("load address overflow");
        }
    }
    bail!("allocated section has no complete load segment")
}

pub fn flash_usage(bytes: &[u8]) -> Result<Usage> {
    let elf =
        object::read::elf::ElfFile32::<object::Endianness>::parse(bytes).context("parse ELF32")?;
    let endian = elf.endian();
    let segments: Vec<_> = elf
        .elf_program_headers()
        .iter()
        .enumerate()
        .filter(|(_, p)| p.p_type(endian) == object::elf::PT_LOAD)
        .map(|(index, p)| LoadSegment {
            index,
            file_offset: u64::from(p.p_offset(endian)),
            file_size: u64::from(p.p_filesz(endian)),
            load_addr: u64::from(p.p_paddr(endian)),
        })
        .collect();
    let mut sections = Vec::new();
    for section in elf.sections() {
        if let SectionFlags::Elf { sh_flags } = section.flags() {
            if sh_flags & u64::from(object::elf::SHF_ALLOC) == 0
                || section.kind() == object::SectionKind::UninitializedData
                || section.size() == 0
            {
                continue;
            }
            let (offset, size) = section
                .file_range()
                .context("allocated section without file range")?;
            sections.push(Section {
                name: section.name().unwrap_or("<unnamed>").to_owned(),
                address: load_address(&segments, offset, size)?,
                size: section.size(),
            });
        }
    }
    Ok(Usage { sections, segments })
}

fn check_segments(segments: &[LoadSegment], region: &Region) -> Result<()> {
    for segment in segments {
        if segment.file_size == 0 {
            continue;
        }
        let end = segment
            .load_addr
            .checked_add(segment.file_size)
            .context("segment address overflow")?;
        let fits = u32::try_from(segment.load_addr)
            .ok()
            .zip(u32::try_from(segment.file_size).ok())
            .is_some_and(|(start, len)| region.contains(start, len));
        if !fits {
            bail!(
                "segment {} range {:#x}..{:#x} outside application slot; bootloader/mode-flag sectors must remain untouched",
                segment.index,
                segment.load_addr,
                end
            );
        }
    }
    Ok(())
}

pub fn check(usage: Usage, budget: Option<u64>, region: &Region) -> Result<Report> {
    check_segments(&usage.segments, region)?;
    let mut linked_end = usage
        .segments
        .iter()
        .filter(|s| s.file_size != 0)
        .map(|s| s.load_addr + s.file_size)
        .max()
        .unwrap_or_default();
    let mut total = 0u64;
    for section in &usage.sections {
        let end = section
            .address
            .checked_add(section.size)
            .context("section address overflow")?;
        let fits = u32::try_from(section.address)
            .ok()
            .zip(u32::try_from(section.size).ok())
            .is_some_and(|(start, len)| region.contains(start, len));
        if !fits {
            bail!(
                "section {} range {:#x}..{:#x} outside application slot {:#x}..{:#x}; bootloader/mode-flag region must remain untouched",
                section.name,
                section.address,
                end,
                region.start,
                region.end()
            );
        }
        linked_end = linked_end.max(end);
        total = total.checked_add(section.size).context("size overflow")?;
    }
    if total == 0 {
        bail!("ELF has zero flash bytes");
    }
    if let Some(limit) = budget
        && total > limit
    {
        bail!("flash total {total} exceeds budget {limit}");
    }
    let linked_span = linked_end - u64::from(region.start);
    let aligned_end = u64::from(region.len & !3);
    let free = aligned_end
        .checked_sub(linked_span.next_multiple_of(4))
        .context("linked payload uses transfer-only padding")?;
    Ok(Report {
        sections: usage.sections,
        total,
        linked_span,
        free,
    })
}

/// Linked SRAM use. flip-link moves data above the stack. On an SRAM
/// remap the reserved table, DMA and latch stay below it instead.
#[derive(Debug)]
pub struct RamUsage {
    /// Allocated section bytes, including .reserved.
    pub static_ram: u32,
    /// Linked stack space. Only a workload can measure the high-water mark.
    pub stack_capacity: u32,
    /// Top-of-bank history excluded from all ELF sections.
    pub retained: u32,
}

pub fn ram_usage(elf: &object::File<'_>, layout: MemoryLayout) -> Result<RamUsage> {
    let symbol = |name| -> Result<u32> {
        let address = elf
            .symbol_by_name(name)
            .with_context(|| format!("missing {name}"))?
            .address();
        Ok(u32::try_from(address)?)
    };
    let sp = symbol("_stack_start")?;
    let bank = layout.stack_bank;
    ensure!(
        sp.is_multiple_of(8) && sp > bank.start && sp <= bank.end(),
        "initial stack {sp:#x} outside usable SRAM"
    );
    let table = elf
        .section_by_name(".vector_table")
        .context("missing vector table")?
        .data()?;
    ensure!(
        table.get(..4) == Some(sp.to_le_bytes().as_slice()),
        "incorrect vector stack"
    );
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
                symbol(name)? == expected,
                "{name} disagrees with SRAM reservations"
            );
        }
        let section = elf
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
            symbol("_stack_end")? == bank.start,
            "incorrect stack lower bound"
        );
        ensure!(
            elf.section_by_name(".reserved").is_none(),
            "unexpected SRAM reservations"
        );
    }
    let mut sections = Vec::new();
    for section in elf.sections() {
        let name = section.name()?;
        if section.size() == 0 || name == ".reserved" {
            continue;
        }
        if let SectionFlags::Elf { sh_flags } = section.flags()
            && sh_flags & u64::from(object::elf::SHF_ALLOC) != 0
            && (sh_flags & u64::from(object::elf::SHF_WRITE) != 0
                || matches!(name, ".data" | ".bss" | ".uninit"))
        {
            sections.push((section.address(), section.size(), name));
        }
    }
    let static_ram = reserved + check_data(&mut sections, sp, bank)?;
    Ok(RamUsage {
        static_ram,
        stack_capacity: sp - bank.start,
        retained: layout.retained.len,
    })
}

fn check_data(sections: &mut [(u64, u64, &str)], sp: u32, bank: Region) -> Result<u32> {
    let mut end = u64::from(sp);
    let mut total = 0;
    sections.sort_unstable_by_key(|s| s.0);
    for &(address, bytes, name) in sections.iter() {
        ensure!(
            address >= end,
            "{name} overlaps the stack or another section"
        );
        end = address
            .checked_add(bytes)
            .context("SRAM section address overflow")?;
        ensure!(
            end <= u64::from(bank.end()),
            "{name} exceeds available SRAM by {} bytes",
            end - u64::from(bank.end())
        );
        total += u32::try_from(bytes)?;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn data_cannot_overwrite_stack_retention_or_another_section() {
        let bank = Region::new(0x2000_0000, 0x3fff0);
        let sp = 0x2003_0000;
        let data = (0x2003_0000, 32, ".data");
        let bss = (0x2003_0020, 1024, ".bss");
        assert_eq!(check_data(&mut [bss, data], sp, bank).unwrap(), 1056);
        assert!(check_data(&mut [data, data], sp, bank).is_err());
        assert!(check_data(&mut [data], sp + 8, bank).is_err());
        assert!(check_data(&mut [(0x2003_fff0, 4, ".uninit")], sp, bank).is_err());
    }

    #[test]
    fn maps_file_ranges_safely() {
        let segments = [LoadSegment {
            index: 0,
            file_offset: 10,
            file_size: 20,
            load_addr: 100,
        }];
        assert_eq!(load_address(&segments, 12, 3).unwrap(), 102);
        assert!(load_address(&segments, 9, 1).is_err());
        assert!(load_address(&segments, 29, 2).is_err());
        assert!(load_address(&segments, u64::MAX, 2).is_err());
        assert!(
            load_address(
                &[LoadSegment {
                    index: 0,
                    file_offset: 0,
                    file_size: 2,
                    load_addr: u64::MAX
                }],
                1,
                1
            )
            .is_err()
        );
    }
    fn usage(address: u64, size: u64) -> Usage {
        Usage {
            segments: vec![],
            sections: vec![Section {
                name: "text".into(),
                address,
                size,
            }],
        }
    }
    #[test]
    fn alignment_and_padding_are_not_available_to_the_linker() {
        let region = Region::new(0x0800_2000, 0x401);
        let mut image = usage(0x0800_2000, 0x100);
        image.sections.push(Section {
            name: "text".into(),
            address: 0x0800_2200,
            size: 0x11,
        });
        let result = check(image, None, &region).unwrap();
        assert_eq!(result.total, 0x111);
        assert_eq!(result.linked_span, 0x211);
        assert_eq!(result.free, 0x400 - 0x214);
        assert!(check(usage(0x0800_2400, 1), None, &region).is_err());
    }

    #[test]
    fn checks_budget_bounds_and_empty() {
        let region = Region {
            start: 100,
            len: 100,
        };
        assert!(check(usage(100, 50), Some(50), &region).is_ok());
        assert!(check(usage(100, 50), Some(49), &region).is_err());
        assert!(
            check(usage(99, 1), None, &region)
                .unwrap_err()
                .to_string()
                .contains("bootloader/mode-flag")
        );
        assert!(check(usage(199, 2), None, &region).is_err());
        assert!(
            check(
                Usage {
                    sections: vec![],
                    segments: vec![]
                },
                None,
                &region
            )
            .is_err()
        );
    }
    #[test]
    fn rejects_bootloader_segment_and_ignores_empty_ram_segment() {
        let region = Region {
            start: 100,
            len: 100,
        };
        let segment = |addr, size| LoadSegment {
            index: 3,
            file_offset: 0,
            file_size: size,
            load_addr: addr,
        };
        assert!(
            check_segments(&[segment(99, 1)], &region)
                .unwrap_err()
                .to_string()
                .contains("segment 3")
        );
        assert!(check_segments(&[segment(0x2000_0000, 0)], &region).is_ok());
    }
}
