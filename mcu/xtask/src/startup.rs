//! Static check of the start-up sequence in the application ELF (HANDOFF.md).
//!
//! The stock bootloader selects the vector table at the head of the slot image and calls its
//! reset entry with interrupts enabled. The check pins the properties that close that window:
//! the slot's table is the start-up-only table, its reset entry masks interrupts with its first
//! instruction, and the runtime's reset code reaches `__pre_init` before anything else.
use anyhow::{Context, Result, bail};
use board_3h::flash_map::{APP_BASE, EARLY_VECTORS_LEN, RUNTIME_BASE};
use object::{Object, ObjectSection, ObjectSymbol};

// Only targets with the existing two-table startup contract use this check.
#[derive(Clone, Copy)]
pub(crate) struct StartupLayout {
    pub(crate) vectors: crate::faults::VectorLayout,
    pub(crate) app_base: u32,
    pub(crate) early_len: u32,
    pub(crate) runtime_base: u32,
}

pub(crate) const MB3: StartupLayout = StartupLayout {
    vectors: crate::faults::MB3,
    app_base: APP_BASE,
    early_len: EARLY_VECTORS_LEN,
    runtime_base: RUNTIME_BASE,
};

/// `cpsid i`.
const CPSID_I: u16 = 0xb672;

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

fn check_table(words: &[u32], symbols: Symbols, layout: StartupLayout) -> Result<()> {
    let count = layout.vectors.words();
    if words.len() != count {
        bail!(
            "start-up vector table must contain {count} words, got {}",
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

/// Decodes a 32-bit Thumb-2 `b.w` or `bl` at `address`: returns (is `bl`, target).
fn branch_target(first: u16, second: u16, address: u64) -> Option<(bool, u64)> {
    if first & 0xf800 != 0xf000 || second & 0x9000 != 0x9000 {
        return None;
    }
    let link = second & 0x4000 != 0;
    let s = u32::from(first >> 10) & 1;
    let j1 = u32::from(second >> 13) & 1;
    let j2 = u32::from(second >> 11) & 1;
    let i1 = !(j1 ^ s) & 1;
    let i2 = !(j2 ^ s) & 1;
    let imm = (s << 24)
        | (i1 << 23)
        | (i2 << 22)
        | ((u32::from(first) & 0x3ff) << 12)
        | ((u32::from(second) & 0x7ff) << 1);
    // Sign-extend the 25-bit offset.
    let offset = i64::from((imm << 7).cast_signed() >> 7);
    let target = address.checked_add(4)?.checked_add_signed(offset)?;
    Some((link, target))
}

struct Code<'a> {
    data: &'a [u8],
    address: u64,
}

impl Code<'_> {
    fn halfword(&self, address: u64) -> Result<u16> {
        let offset = usize::try_from(
            address
                .checked_sub(self.address)
                .context("instruction before its section")?,
        )?;
        let bytes = self
            .data
            .get(offset..offset.checked_add(2).context("instruction range")?)
            .context("instruction outside its section")?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }
}

// Check the complete fault stub and resolve its PC-relative literals, independent of padding.
fn check_early_fault(code: &Code<'_>, entry: u64, size: u64) -> Result<()> {
    if size != 10 || code.halfword(entry)? != CPSID_I {
        bail!("invalid early fault length or mask");
    }
    let a = code.halfword(entry + 2)?;
    let b = code.halfword(entry + 4)?;
    if a & 0xf800 != 0x4800 || b & 0xf800 != 0x4800 {
        bail!("early fault requires literal loads");
    }
    let ar = (a >> 8) & 7;
    let br = (b >> 8) & 7;
    if ar == br
        || code.halfword(entry + 6)? != 0x6000 | (ar << 3) | br
        || code.halfword(entry + 8)? != 0xe7fe
    {
        bail!("invalid early fault store or park");
    }
    let literal = |at: u64, instruction: u16| -> Result<u32> {
        let address = ((at + 4) & !3) + u64::from(instruction & 0xff) * 4;
        Ok(u32::from(code.halfword(address)?) | (u32::from(code.halfword(address + 2)?) << 16))
    };
    if literal(entry + 2, a)? != 0xe000_ed0c || literal(entry + 4, b)? != 0x05fa_0004 {
        bail!("invalid early fault literals");
    }
    Ok(())
}

// All three register fields in these low-register encodings must be r0-r3.
fn low2(insn: u16) -> bool {
    insn & 0x24 == 0
}
fn allowed_narrow(insn: u16) -> bool {
    match insn {
        0xb662 | 0x4770 => true,
        _ if insn & 0xf800 == 0x4800 => insn & 0x0400 == 0, // ldr literal
        _ if matches!(insn & 0xf800, 0x6000 | 0x6800 | 0x0000 | 0x0800) => low2(insn),
        _ if matches!(insn & 0xfe00, 0x1800 | 0x1a00) => low2(insn) && insn & 0x0100 == 0,
        _ if matches!(insn & 0xf800, 0x2000 | 0x2800 | 0x3000 | 0x3800) => insn & 0x0400 == 0,
        _ if matches!(
            insn & 0xffc0,
            0x4000 | 0x4040 | 0x4280 | 0x4300 | 0x43c0 | 0xb280 | 0xb2c0
        ) =>
        {
            low2(insn)
        }
        _ => false,
    }
}
fn allowed_wide(first: u16, second: u16) -> bool {
    let rd_low = second & 0x8c00 == 0; // bit 15 and high bits of Rd
    let rn_low = first & 0x000c == 0;
    let rm_low = second & 0x000c == 0;
    // Data processing modified immediate: MOV and ORR.
    let mov_imm = first & 0xfbff == 0xf04f && rd_low;
    let orr_imm = first & 0xfbf0 == 0xf040 && rn_low && rd_low;
    // Data processing shifted register: MVN and ORR; Rm must also be low.
    let mvn_reg = first & 0xffef == 0xea6f && rd_low && rm_low;
    let orr_reg = first & 0xffe0 == 0xea40 && rn_low && rd_low && rm_low;
    mov_imm || orr_imm || mvn_reg || orr_reg
}
fn check_entry_code(
    code: &Code<'_>,
    early_reset: u64,
    end: u64,
    reset: u64,
    pre_init: u64,
) -> Result<()> {
    if code.halfword(early_reset)? != CPSID_I {
        bail!("the reset entry must mask interrupts with its first instruction");
    }
    let (mut branches, mut returns, mut enables) = (0, 0, 0);
    let mut previous = None;
    // A branch inside the entry may only land on the start of a decoded instruction, and never
    // on the final `bx lr` (that would skip the `cpsie i` in front of it).
    let mut starts = Vec::new();
    let mut pc = early_reset;
    while pc < end {
        starts.push(pc);
        pc += if matches!(code.halfword(pc)? >> 11, 0b11101..=0b11111) {
            4
        } else {
            2
        };
    }
    let inside = |target: Option<u64>| target.is_some_and(|v| starts.contains(&v) && v + 2 != end);
    let mut pc = early_reset;
    while pc < end {
        let first = code.halfword(pc)?;
        let wide = matches!(first >> 11, 0b11101..=0b11111);
        let size = if wide {
            if pc + 4 > end {
                bail!("truncated instruction at {pc:#x}: {first:#06x}");
            }
            let second = code.halfword(pc + 2)?;
            let branch = branch_target(first, second, pc);
            if branch == Some((false, reset)) {
                branches += 1;
            } else if !allowed_wide(first, second) {
                bail!("disallowed instruction at {pc:#x}: {first:#06x} {second:#06x}");
            }
            4
        } else {
            if first == CPSID_I && pc == early_reset {
                // First instruction is the only permitted cpsid.
            } else if first & 0xf800 == 0xe000 {
                let offset = i64::from((i32::from(first & 0x7ff) << 21) >> 20);
                let target = pc.checked_add(4).and_then(|v| v.checked_add_signed(offset));
                if target == Some(reset) {
                    branches += 1;
                } else if !inside(target) {
                    bail!("disallowed branch at {pc:#x}: {first:#06x}");
                }
            } else if first & 0xf000 == 0xd000 && first & 0x0f00 < 0x0e00 {
                let offset = i64::from((i32::from(first & 0xff) << 24) >> 23);
                let target = pc.checked_add(4).and_then(|v| v.checked_add_signed(offset));
                if !inside(target) {
                    bail!("disallowed branch at {pc:#x}: {first:#06x}");
                }
            } else if !allowed_narrow(first) {
                bail!("disallowed instruction at {pc:#x}: {first:#06x}");
            }
            if first == 0x4770 {
                returns += 1;
                if pc + 2 != end || previous != Some(0xb662) {
                    bail!("bx lr at {pc:#x} must be last and immediately follow cpsie i");
                }
            }
            if first == 0xb662 {
                enables += 1;
            }
            2
        };
        previous = if wide { None } else { Some(first) };
        pc += size;
    }
    if pc != end || branches != 1 || returns != 1 || enables != 1 {
        bail!("reset entry needs exactly one branch to Reset, bx lr and cpsie i");
    }
    match branch_target(code.halfword(reset)?, code.halfword(reset + 2)?, reset) {
        Some((true, target)) if target == pre_init => {}
        _ => bail!("the runtime's reset code must call __pre_init first"),
    }
    Ok(())
}

pub fn check(bytes: &[u8]) -> Result<()> {
    check_layout(bytes, MB3)
}

pub(crate) fn check_layout(bytes: &[u8], layout: StartupLayout) -> Result<()> {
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
    if early.address() != u64::from(layout.app_base) {
        bail!("the start-up vector table must be the table the bootloader selects (APP_BASE)");
    }
    let data = early.data()?;
    if data.len() > usize::try_from(layout.early_len)? || data.len() % 4 != 0 {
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
        layout,
    )?;
    let runtime = elf
        .section_by_name(".vector_table")
        .context("missing run-time vector table")?;
    if runtime.address() != u64::from(layout.runtime_base)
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

    const VECTOR_WORDS: usize = MB3.vectors.words();
    const SYMBOLS: Symbols = Symbols {
        stack: 0x2003_e560,
        reset: 0x0800_c630,
        halt: 0x0800_c636,
        mask: 0x0800_c63a,
    };

    fn table() -> Vec<u32> {
        (0..VECTOR_WORDS)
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
    fn early_fault_sequence_and_rejections() {
        let words = [
            (0, 0xb672),
            (2, 0x4802),
            (4, 0x4902),
            (6, 0x6001),
            (8, 0xe7fe),
            (12, 0xed0c),
            (14, 0xe000),
            (16, 0x0004),
            (18, 0x05fa),
        ];
        let run = |words: &[(u64, u16)], size| {
            let data = code(words, 0, 20);
            check_early_fault(
                &Code {
                    data: &data,
                    address: 0,
                },
                0,
                size,
            )
        };
        run(&words, 10).unwrap();
        for index in [0, 4, 5, 8] {
            let mut bad = words;
            bad[index].1 ^= 1;
            assert!(run(&bad, 10).is_err());
        }
        assert!(run(&words, 12).is_err()); // extra store
    }
    #[test]
    fn accepts_the_start_up_table_and_rejects_any_other_entry() {
        let good = table();
        check_table(&good, SYMBOLS, MB3).unwrap();
        assert!(check_table(&good[..VECTOR_WORDS - 1], SYMBOLS, MB3).is_err());
        // Every entry is pinned: a run-time handler in any position is refused.
        for index in 0..VECTOR_WORDS {
            let mut bad = good.clone();
            bad[index] = 0x0801_0001;
            let error = check_table(&bad, SYMBOLS, MB3).unwrap_err().to_string();
            assert!(error.contains(&format!("vector {index} ")), "{error}");
        }
        // A function entry without the Thumb bit is refused.
        let mut bad = good.clone();
        bad[16] &= !1;
        assert!(check_table(&bad, SYMBOLS, MB3).is_err());
    }

    #[test]
    fn early_vectors_use_the_selected_external_count() {
        let short = StartupLayout {
            vectors: crate::faults::VectorLayout {
                external: 60,
                reserved: &[],
                bound: &[],
            },
            ..MB3
        };
        let words = table();
        check_table(&words[..76], SYMBOLS, short).unwrap();
        assert!(check_table(&words, SYMBOLS, short).is_err());
    }

    #[test]
    fn decodes_the_branches_of_a_real_build() {
        // `b.w 0x800c5c8` at 0x800c632 and `bl 0x800c620` at 0x800c5c8, taken from a build.
        assert_eq!(
            branch_target(0xf7ff, 0xbfc9, 0x0800_c632),
            Some((false, 0x0800_c5c8))
        );
        assert_eq!(
            branch_target(0xf000, 0xf82a, 0x0800_c5c8),
            Some((true, 0x0800_c620))
        );
        // Not a 32-bit branch: `cpsid i`, `ldr r0, [pc, #8]`.
        assert_eq!(branch_target(CPSID_I, 0xf7ff, 0), None);
        assert_eq!(branch_target(0x4802, 0xf380, 0), None);
    }

    fn code(words: &[(u64, u16)], base: u64, len: usize) -> Vec<u8> {
        let mut data = vec![0; len];
        for &(address, halfword) in words {
            let offset = usize::try_from(address - base).unwrap();
            data[offset..offset + 2].copy_from_slice(&halfword.to_le_bytes());
        }
        data
    }

    #[test]
    fn requires_mask_first_then_reset_then_pre_init() {
        const BASE: u64 = 0x0800_c5c8;
        const RESET: u64 = BASE;
        const PRE_INIT: u64 = 0x0800_c620;
        const EARLY_RESET: u64 = 0x0800_c630;
        let good = [
            (RESET, 0xf000),
            (RESET + 2, 0xf82a),
            (EARLY_RESET, CPSID_I),
            (EARLY_RESET + 2, 0xf7ff),
            (EARLY_RESET + 4, 0xbfc9),
            (EARLY_RESET + 6, 0xb662),
            (EARLY_RESET + 8, 0x4770),
        ];
        let run = |words: &[(u64, u16)]| {
            let data = code(words, BASE, 0x80);
            check_entry_code(
                &Code {
                    data: &data,
                    address: BASE,
                },
                EARLY_RESET,
                EARLY_RESET + 10,
                RESET,
                PRE_INIT,
            )
        };
        run(&good).unwrap();
        // The mask is not the first instruction.
        let mut bad = good;
        bad[2].1 = 0xbf00;
        assert!(run(&bad).unwrap_err().to_string().contains("mask"));
        // The entry goes somewhere else than the runtime's reset code.
        let mut bad = good;
        bad[4].1 = 0xbfca;
        assert!(run(&bad).is_err());
        let mut bad = good;
        bad[5].1 = 0xb400;
        assert!(run(&bad).is_err());
        let mut bad = good;
        bad[6].1 = 0xbf00;
        assert!(run(&bad).is_err());
        // The reset code does something before `__pre_init` (as with `set-vtor`).
        let mut bad = good;
        bad[0].1 = 0x4802;
        assert!(run(&bad).unwrap_err().to_string().contains("__pre_init"));
        // A call to another function is not enough.
        let mut bad = good;
        bad[1].1 = 0xf82b;
        assert!(run(&bad).unwrap_err().to_string().contains("__pre_init"));
    }
    #[test]
    fn strict_allowlist_and_control_flow() {
        const BASE: u64 = 0x0800_c5c8;
        const RESET: u64 = BASE;
        const PRE_INIT: u64 = 0x0800_c620;
        const EARLY: u64 = 0x0800_c630;
        // A representative entry with the real b.w encoding and two replaceable slots.
        let run = |slots: &[u16]| {
            let mut words = vec![
                (RESET, 0xf000),
                (RESET + 2, 0xf82a),
                (EARLY, CPSID_I),
                (EARLY + 2, 0xf7ff),
                (EARLY + 4, 0xbfc9),
            ];
            for (i, word) in slots.iter().enumerate() {
                words.push((EARLY + 6 + i as u64 * 2, *word));
            }
            let data = code(&words, BASE, 0x100);
            check_entry_code(
                &Code {
                    data: &data,
                    address: BASE,
                },
                EARLY,
                EARLY + 6 + slots.len() as u64 * 2,
                RESET,
                PRE_INIT,
            )
        };
        run(&[
            0x4800, 0x6801, 0x0c0a, 0xb2ca, 0x43d2, 0x431a, 0x6001, 0xb662, 0x4770,
        ])
        .unwrap();
        for instruction in [
            0x4685, 0xb001, 0x4700, 0xb401, 0xbc01, 0xb100, 0xbf08, 0x6804, 0x6020,
        ] {
            let error = run(&[instruction, 0xb662, 0x4770]).unwrap_err().to_string();
            assert!(
                error.contains("0x800c636") && error.contains(&format!("{instruction:#06x}")),
                "{error}"
            );
        }
        for wide in [
            [0xf8d0, 0x0000],
            [0xf000, 0xf800],
            [0xf380, 0x8808],
            [0xf044, 0x0002],
            [0xea40, 0x0401],
            [0xea40, 0x0004],
        ] {
            assert!(run(&[wide[0], wide[1], 0xb662, 0x4770]).is_err());
        }
        assert!(run(&[0x4770, 0xb662, 0x4770]).is_err());
        assert!(run(&[0xb662, 0x2000, 0x4770]).is_err());
        // A branch into the second half of a wide instruction, and one straight to the return.
        assert!(run(&[0xe000, 0xf04f, 0x0102, 0xb662, 0x4770]).is_err());
        assert!(run(&[0xe000, 0xb662, 0x4770]).is_err());
        assert!(run(&[0xd000, 0xb662, 0x4770]).is_err());
        // A branch to the start of an instruction is fine.
        run(&[0xe7ff, 0xb662, 0x4770]).unwrap();
        // A second short branch to Reset at EARLY+6 (offset -0x72).
        assert!(run(&[0xe7c7, 0xb662, 0x4770]).is_err());
        for wide in [
            [0xf041, 0x0102],
            [0xf04f, 0x0102],
            [0xea6f, 0x0102],
            [0xea41, 0x0102],
        ] {
            run(&[wide[0], wide[1], 0xb662, 0x4770]).unwrap();
        }
    }
    #[test]
    fn assembled_reset_entry_is_allowed() {
        const BASE: u64 = 0x0800_c5c8;
        const EARLY: u64 = 0x0800_c630;
        // Assembled stage, with its b.w relocated to BASE and without the literal pool.
        let halfwords = [
            0xb672, 0x4815, 0x6801, 0x0c0a, 0x4b14, 0x0c1b, 0x429a, 0xd111, 0xb2ca, 0x0a0b, 0xb2db,
            0x43d2, 0xb2d2, 0x429a, 0xd10a, 0x2b03, 0xd808, 0xd00b, 0x3301, 0x021a, 0x43db, 0xb2db,
            0x431a, 0x490b, 0x4311, 0xe000, 0x490a, 0x6001, 0xf7ff, 0xbfae, 0x4909, 0x6001, 0x4809,
            0xf04f, 0x6100, 0x6001, 0x4808, 0x6801, 0xf041, 0x0102, 0x6001, 0xb662, 0x4770,
        ];
        let mut words = vec![(BASE, 0xf000), (BASE + 2, 0xf82a)];
        words.extend(
            halfwords
                .iter()
                .enumerate()
                .map(|(i, &word)| (EARLY + i as u64 * 2, word)),
        );
        let data = code(&words, BASE, 0x100);
        check_entry_code(
            &Code {
                data: &data,
                address: BASE,
            },
            EARLY,
            EARLY + halfwords.len() as u64 * 2,
            BASE,
            0x0800_c620,
        )
        .unwrap();
    }
}
