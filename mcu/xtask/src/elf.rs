//! Cortex-M vector and memory checks shared by firmware build adapters.
use crate::size;
use anyhow::{Context, Result, ensure};
use object::{Object, ObjectSection, ObjectSymbol};
use purifier_profiles::memory::Region;

pub fn vectors<'a>(file: &object::File<'a>, runtime: Region, bytes: u32) -> Result<&'a [u8]> {
    let table = file
        .section_by_name(".vector_table")
        .context("missing vector table")?;
    ensure!(
        table.address() == u64::from(runtime.start) && table.size() == u64::from(bytes),
        "wrong runtime vector layout"
    );
    let raw = table.data()?;
    let vectors = raw.as_chunks::<4>().0;
    for (index, word) in vectors.iter().enumerate().skip(1) {
        let address = u32::from_le_bytes(*word);
        ensure!(
            address == 0 || address & 1 == 1 && runtime.contains(address & !1, 2),
            "invalid handler in vector {index}"
        );
    }
    let reset = u32::from_le_bytes(*vectors.get(1).context("missing reset vector")?);
    ensure!(
        reset & 1 == 1 && u64::from(reset & !1) == file.entry() & !1,
        "incorrect reset entry"
    );
    Ok(raw)
}

/// ELF section totals and occupied load span for a caller-supplied image region.
pub fn flash(bytes: &[u8], program: Region, budget_kib: Option<u32>) -> Result<size::Report> {
    size::check(
        size::flash_usage(bytes)?,
        budget_kib.map(|v| u64::from(v) * 1024),
        &program,
    )
}

/// Check the bytes in the selected ELF section, including the selector.
pub fn check_marker(file: &object::File<'_>, name: &str, expected: &[u8]) -> Result<()> {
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
