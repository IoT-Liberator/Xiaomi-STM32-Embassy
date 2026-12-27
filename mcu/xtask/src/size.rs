//! Measure linked flash sections and check that they fit the selected application region.
use anyhow::{Context, Result, bail};
use object::{Object, ObjectSection, SectionFlags, read::elf::ProgramHeader};
use purifier_boards::flash_map::Region;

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
    pub total: u64,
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
    Ok(Report {
        sections: usage.sections,
        total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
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
