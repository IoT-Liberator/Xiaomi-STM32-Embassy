//! Check the startup sequence in the application ELF (docs/firmware/handoff.md).
//!
//! The stock bootloader selects the vector table at the head of the slot image and calls its
//! reset entry with interrupts enabled. The check pins the properties that close that window:
//! the slot's table is the start-up-only table, its reset entry masks interrupts with its first
//! instruction, and the runtime's reset code reaches `__pre_init` before anything else.
use crate::{
    entry_code::{check_early_fault, check_entry_code},
    thumb::Code,
    vectors::VECTORS,
};
use anyhow::{Context, Result, bail};
use object::{Object, ObjectSection, ObjectSymbol};
use purifier_profiles::memory::MemoryLayout;

/// What each entry of the start-up table must point to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Stack,
    Reset,
    Halt,
    Mask,
    Zero,
}

const fn expected(index: usize) -> Entry {
    match index {
        0 => Entry::Stack,
        1 => Entry::Reset,
        2..=6 => Entry::Halt,
        7..=10 | 13 => Entry::Zero,
        _ => Entry::Mask,
    }
}

/// Addresses of the start-up symbols (without the Thumb bit).
#[derive(Clone, Copy, Debug)]
struct Symbols {
    stack: u64,
    reset: u64,
    halt: u64,
    mask: u64,
}

fn check_table(words: &[u32], symbols: Symbols) -> Result<()> {
    if words.len() != VECTORS {
        bail!(
            "start-up vector table must contain {VECTORS} words, got {}",
            words.len()
        );
    }
    for (index, &word) in words.iter().enumerate() {
        let function = |address: u64| u64::from(word) == (address | 1);
        let ok = match expected(index) {
            Entry::Stack => u64::from(word) == symbols.stack,
            Entry::Reset => function(symbols.reset),
            Entry::Halt => function(symbols.halt),
            Entry::Mask => function(symbols.mask),
            Entry::Zero => word == 0,
        };
        if !ok {
            bail!(
                "start-up vector {index} is {word:#010x}, expected {:?}",
                expected(index)
            );
        }
    }
    Ok(())
}

pub fn check(bytes: &[u8], layout: MemoryLayout) -> Result<()> {
    let elf = object::File::parse(bytes).context("parse app ELF")?;
    let address = |name: &str| -> Result<u64> {
        elf.symbols()
            .find(|s| s.name().ok() == Some(name) && !s.is_undefined())
            .map(|s| s.address() & !1)
            .with_context(|| format!("missing symbol {name}"))
    };
    let early = elf
        .section_by_name(".early_vectors")
        .context("missing start-up vector table (.early_vectors)")?;
    if early.address() != u64::from(layout.early.start) {
        bail!("the start-up vector table must be the table the bootloader selects (APP_BASE)");
    }
    let data = early.data()?;
    if data.len() > usize::try_from(layout.early.len)? || data.len() % 4 != 0 {
        bail!("invalid start-up vector table length {}", data.len());
    }
    let words: Vec<_> = data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect();
    let early_reset = address("__early_reset")?;
    check_table(
        &words,
        Symbols {
            // The stack symbol is a plain address, not a function.
            stack: elf
                .symbols()
                .find(|s| s.name().ok() == Some("_stack_start"))
                .context("missing _stack_start")?
                .address(),
            reset: early_reset,
            halt: address("__early_fault")?,
            mask: address("__early_mask")?,
        },
    )?;
    let runtime = elf
        .section_by_name(".vector_table")
        .context("missing run-time vector table")?;
    if runtime.address() != u64::from(layout.runtime.start)
        || address("__vector_table")? != runtime.address()
    {
        bail!("the run-time vector table must start at RUNTIME_BASE");
    }
    let reset = address("Reset")?;
    let text = elf
        .sections()
        .find(|s| s.address() <= early_reset && early_reset < s.address().saturating_add(s.size()))
        .context("the reset entry is in no section")?;
    check_entry_code(
        &Code {
            data: text.data()?,
            address: text.address(),
        },
        early_reset,
        early_reset
            + elf
                .symbols()
                .find(|s| s.name().ok() == Some("__early_reset"))
                .context("missing reset symbol")?
                .size(),
        reset,
        address("__pre_init")?,
    )?;
    let fault = address("__early_fault")?;
    let fault_symbol = elf
        .symbols()
        .find(|s| s.name().ok() == Some("__early_fault"))
        .context("missing early fault symbol")?;
    let fault_section = elf
        .sections()
        .find(|s| s.address() <= fault && fault < s.address().saturating_add(s.size()))
        .context("early fault outside sections")?;
    check_early_fault(
        &Code {
            data: fault_section.data()?,
            address: fault_section.address(),
        },
        fault,
        fault_symbol.size(),
    )?;
    println!("start-up: slot table is start-up-only, reset entry masks interrupts first");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYMBOLS: Symbols = Symbols {
        stack: 0x2003_e560,
        reset: 0x0800_c630,
        halt: 0x0800_c636,
        mask: 0x0800_c63a,
    };

    fn table() -> Vec<u32> {
        (0..VECTORS)
            .map(|index| match expected(index) {
                Entry::Stack => SYMBOLS.stack as u32,
                Entry::Reset => SYMBOLS.reset as u32 | 1,
                Entry::Halt => SYMBOLS.halt as u32 | 1,
                Entry::Mask => SYMBOLS.mask as u32 | 1,
                Entry::Zero => 0,
            })
            .collect()
    }

    #[test]
    fn accepts_the_start_up_table_and_rejects_any_other_entry() {
        let good = table();
        check_table(&good, SYMBOLS).unwrap();
        assert!(check_table(&good[..VECTORS - 1], SYMBOLS).is_err());
        // Every entry is pinned: a run-time handler in any position is refused.
        for index in 0..VECTORS {
            let mut bad = good.clone();
            bad[index] = 0x0801_0001;
            let error = check_table(&bad, SYMBOLS).unwrap_err().to_string();
            assert!(error.contains(&format!("vector {index} ")), "{error}");
        }
        // A function entry without the Thumb bit is refused.
        let mut bad = good.clone();
        bad[16] &= !1;
        assert!(check_table(&bad, SYMBOLS).is_err());
    }
}
