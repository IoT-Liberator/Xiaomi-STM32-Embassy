use anyhow::{Context, Result, bail};
use object::{Object, ObjectSection, ObjectSymbol};

// These are target data. Do not reuse the 3H handler list for another product
// merely because it has the same number of external interrupts.
#[derive(Clone, Copy)]
pub(crate) struct VectorLayout {
    pub(crate) external: usize,
    pub(crate) reserved: &'static [u16],
    pub(crate) bound: &'static [(u16, &'static str)],
}

impl VectorLayout {
    pub(crate) const fn words(self) -> usize {
        16 + self.external
    }
}

// stm32-metapac 21.0.0 chips/stm32f412re/pac.rs defines 97 external vectors.
pub(crate) const MB3: VectorLayout = VectorLayout {
    external: 97,
    reserved: RESERVED_IRQS,
    bound: BOUND_IRQS,
};
const RESERVED_IRQS: &[u16] = &[
    48, 52, 53, 74, 75, 76, 77, 78, 79, 82, 83, 86, 87, 88, 89, 90, 91, 93, 94,
];

// Add an IRQ only after checking that its handler cannot hang.
const BOUND_IRQS: &[(u16, &str)] = &[
    (6, "EXTI0"),
    (10, "EXTI4"),
    // Touch key IRQ on PC7: the embassy EXTI handler clears and masks the line and wakes its waiter.
    (23, "EXTI9_5"),
    (28, "TIM2"),
    // Supervisor tick and deadline: returns after a flag read, or enters the fault stop on purpose.
    (30, "TIM4"),
    (37, "USART1"),
    // Forwards the supervisor tick below the critical-section mask (no SDIO on this board): one signal, returns.
    (49, "SDIO"),
    // PM sensor: same bounded buffered interrupt handler as USART1.
    (71, "USART6"),
    // Hosts the motor interrupt executor (no SPI4 on this board); same body the TIM4 vector had.
    (84, "SPI4"),
];

#[derive(Debug, PartialEq, Eq)]
struct VectorCounts {
    default: usize,
    bound: usize,
    zero: usize,
}

fn check_vectors(
    layout: VectorLayout,
    vectors: &[u32],
    reset: u64,
    default: u64,
    hard: u64,
    bound: &[(u16, &str, Option<u64>)],
    [default_runtime, hard_runtime]: [Option<u64>; 2],
) -> Result<VectorCounts> {
    let address = |n: u64| n & !1;
    if reset == 0 || default == 0 || hard == 0 {
        bail!("missing core handler address");
    }
    if default_runtime.is_some_and(|n| address(n) == address(default))
        || hard_runtime.is_some_and(|n| address(n) == address(hard))
    {
        bail!("fault handler aliases a cortex-m-rt default");
    }
    if !layout
        .bound
        .iter()
        .copied()
        .eq(bound.iter().map(|(irq, name, _)| (*irq, *name)))
    {
        bail!("resolved handler list differs from target allowlist");
    }
    let words = layout.words();
    if vectors.len() != words {
        bail!(
            "vector table must contain {words} words, got {}",
            vectors.len()
        );
    }
    for (index, &vector) in vectors.iter().enumerate().take(16).skip(1) {
        let value = u64::from(vector);
        let expected = match index {
            1 => Some(reset),
            2 | 4..=6 | 11 | 12 | 14 | 15 => Some(default),
            3 => Some(hard),
            7..=10 | 13 => None,
            _ => unreachable!(),
        };
        match expected {
            Some(target) if value & 1 == 1 && address(value) == address(target) => {}
            None if value == 0 => {}
            _ => bail!("invalid core vector {index}: {value:#x}"),
        }
    }
    for &(irq, name, target) in bound {
        let target = target.with_context(|| format!("missing bound IRQ {irq} symbol {name}"))?;
        let value = *vectors
            .get(16 + usize::from(irq))
            .with_context(|| format!("missing bound IRQ {irq} vector"))?;
        if target == 0
            || address(target) == address(default)
            || value & 1 == 0
            || address(u64::from(value)) != address(target)
        {
            bail!("stale BOUND_IRQS entry for IRQ {irq} ({name})");
        }
    }
    let mut counts = VectorCounts {
        default: 0,
        bound: 0,
        zero: 0,
    };
    for (irq, &value) in vectors[16..].iter().enumerate() {
        if layout.reserved.contains(&(irq as u16)) {
            if value != 0 {
                bail!("reserved IRQ {irq} must be zero");
            }
            counts.zero += 1;
        } else if value == 0 {
            bail!("implemented IRQ {irq} has a zero vector");
        } else if value & 1 == 0 {
            bail!("external IRQ {irq} has a non-Thumb vector");
        } else if address(u64::from(value)) == address(default) {
            counts.default += 1;
        } else if bound.iter().any(|&(n, _, target)| {
            usize::from(n) == irq && target.is_some_and(|n| address(n) == address(u64::from(value)))
        }) {
            counts.bound += 1;
        } else {
            bail!(
                "external IRQ {irq} has an unlisted handler; add it to BOUND_IRQS after checking the handler cannot hang"
            );
        }
    }
    Ok(counts)
}

// Validate every instruction and both PC-relative literals in the HardFault stub.
fn check_hardfault_entry(
    section: &[u8],
    section_addr: u64,
    entry: u64,
    stack: u64,
    halt: u64,
) -> Result<()> {
    let entry = entry & !1;
    let offset = usize::try_from(
        entry
            .checked_sub(section_addr)
            .context("HardFault before section")?,
    )?;
    let code = section.get(offset..).context("HardFault outside section")?;
    let halfword = |offset: usize| -> Result<u16> {
        let bytes = code
            .get(offset..offset + 2)
            .context("truncated HardFault instructions")?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    };
    let first = halfword(0)?;
    let second = halfword(6)?;
    if first & 0xff00 != 0x4800
        || halfword(2)? != 0xf380
        || halfword(4)? != 0x8808
        || second & 0xff00 != 0x4800
        || halfword(8)? != 0x4700
    {
        bail!("HardFault must load MSP then load and branch to halt");
    }
    let literal = |insn_offset: u64, insn: u16| -> Result<u64> {
        let pc = entry
            .checked_add(insn_offset)
            .and_then(|n| n.checked_add(4))
            .context("HardFault PC overflow")?
            & !3;
        let addr = pc
            .checked_add(u64::from(insn & 0xff) * 4)
            .context("HardFault literal overflow")?;
        let offset = usize::try_from(
            addr.checked_sub(section_addr)
                .context("literal before section")?,
        )?;
        let bytes = section
            .get(offset..offset.checked_add(4).context("literal range overflow")?)
            .context("HardFault literal outside section")?;
        Ok(u64::from(u32::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3],
        ])))
    };
    if literal(0, first)? != stack {
        bail!("HardFault stack literal does not equal _stack_start");
    }
    if halt == 0 || literal(6, second)? != (halt | 1) {
        bail!("HardFault halt literal must point to Thumb halt function");
    }
    Ok(())
}

pub fn check(bytes: &[u8]) -> Result<()> {
    check_layout(bytes, MB3)
}

pub(crate) fn check_layout(bytes: &[u8], layout: VectorLayout) -> Result<()> {
    let elf = object::File::parse(bytes).context("parse app ELF")?;
    let symbol = |name: &str| {
        elf.symbols()
            .find(|s| s.name().ok() == Some(name) && !s.is_undefined())
    };
    for sym in elf.symbols() {
        let name = sym.name().unwrap_or("");
        if name.contains("panic_probe") || name.contains("panic-probe") {
            bail!("panic-probe symbol is linked: {name}");
        }
    }
    let reset = symbol("Reset").context("missing Reset")?.address();
    let default = symbol("DefaultHandler")
        .context("missing DefaultHandler")?
        .address();
    let hard = symbol("HardFault").context("missing HardFault")?;
    let hard_addr = hard.address();
    let section =
        elf.section_by_index(hard.section_index().context("HardFault has no section")?)?;
    check_hardfault_entry(
        section.data()?,
        section.address(),
        hard_addr,
        symbol("_stack_start")
            .context("missing _stack_start")?
            .address(),
        symbol("__fault_hard_fault_halt")
            .context("missing HardFault halt function")?
            .address(),
    )?;
    let data = elf
        .section_by_name(".vector_table")
        .context("missing vector table")?
        .data()?;
    if data.len() % 4 != 0 {
        bail!("invalid vector table length");
    }
    let vectors: Vec<_> = data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect();
    let bound: Vec<_> = layout
        .bound
        .iter()
        .map(|&(irq, name)| (irq, name, symbol(name).map(|s| s.address())))
        .collect();
    let counts = check_vectors(
        layout,
        &vectors,
        reset,
        default,
        hard_addr,
        &bound,
        [
            symbol("DefaultHandler_").map(|s| s.address()),
            symbol("HardFault_").map(|s| s.address()),
        ],
    )?;
    println!(
        "external vectors: {} default, {} bound, {} zero",
        counts.default, counts.bound, counts.zero
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const RESET: u64 = 0x100;
    const DEFAULT: u64 = 0x200;
    const HARD: u64 = 0x300;
    const STACK: u64 = 0x2003_e860;
    const HALT: u64 = 0x0801_5400;

    type TestBound = Vec<(u16, &'static str, Option<u64>)>;
    fn test_vectors(layout: VectorLayout) -> (Vec<u32>, TestBound) {
        let mut v = vec![0; layout.words()];
        for i in [2, 4, 5, 6, 11, 12, 14, 15] {
            v[i] = DEFAULT as u32 | 1;
        }
        v[1] = RESET as u32 | 1;
        v[3] = HARD as u32 | 1;
        for value in &mut v[16..] {
            *value = DEFAULT as u32 | 1;
        }
        for &irq in layout.reserved {
            v[16 + usize::from(irq)] = 0;
        }
        let bound: Vec<_> = layout
            .bound
            .iter()
            .enumerate()
            .map(|(i, &(irq, name))| {
                let target = 0x400 + (i as u64) * 4;
                v[16 + usize::from(irq)] = target as u32 | 1;
                (irq, name, Some(target))
            })
            .collect();
        (v, bound)
    }
    fn verify(v: &[u32], b: &[(u16, &str, Option<u64>)]) -> Result<VectorCounts> {
        check_vectors(MB3, v, RESET, DEFAULT, HARD, b, [Some(0x500), Some(0x600)])
    }
    #[test]
    fn validates_core_and_external_allowlist() {
        let (v, b) = test_vectors(MB3);
        assert_eq!(
            verify(&v, &b).unwrap(),
            VectorCounts {
                default: 69,
                bound: 9,
                zero: 19
            }
        );
        assert!(verify(&v[..16 + 38], &b).is_err());
        let mut changed = v.clone();
        changed[16 + 1] = 0;
        assert!(verify(&changed, &b).is_err());
        changed = v.clone();
        changed[16 + 48] = DEFAULT as u32 | 1;
        assert!(verify(&changed, &b).is_err());
        changed = v.clone();
        changed[16 + 3] = 0x701;
        assert!(
            verify(&changed, &b)
                .unwrap_err()
                .to_string()
                .contains("IRQ 3")
        );
        changed = v.clone();
        changed[4] = 0;
        assert!(verify(&changed, &b).is_err());
        changed = v.clone();
        changed[16 + 2] &= !1;
        assert!(verify(&changed, &b).is_err());
        changed = v.clone();
        changed[16 + 6] = DEFAULT as u32 | 1;
        assert!(verify(&changed, &b).is_err());
        changed = v.clone();
        changed[11] = 0x701;
        assert!(verify(&changed, &b).is_err());
        changed = v.clone();
        changed[7] = DEFAULT as u32 | 1;
        assert!(verify(&changed, &b).is_err());
        let mut missing = b.clone();
        missing[0].2 = None;
        assert!(verify(&v, &missing).is_err());
        assert!(check_vectors(MB3, &v, RESET, DEFAULT, HARD, &b, [Some(DEFAULT), None]).is_err());
        assert!(check_vectors(MB3, &v, RESET, DEFAULT, HARD, &b, [None, Some(HARD)]).is_err());
    }

    #[test]
    fn short_table_is_valid_only_with_its_own_layout() {
        // Synthetic fixture, not a binding for a new hardware port.
        const SHORT: VectorLayout = VectorLayout {
            external: 60,
            reserved: &[],
            bound: &[(6, "EXTI0"), (23, "EXTI9_5")],
        };
        let (mut words, bound) = test_vectors(SHORT);
        let validate =
            |v: &[u32]| check_vectors(SHORT, v, RESET, DEFAULT, HARD, &bound, [None, None]);
        assert_eq!(
            validate(&words).unwrap(),
            VectorCounts {
                default: 58,
                bound: 2,
                zero: 0
            }
        );
        assert!(verify(&words, &bound).is_err());
        assert!(validate(&words[..75]).is_err());
        words[16 + 52] = 0;
        assert!(validate(&words).is_err());
    }

    fn stub(entry: u64) -> Vec<u8> {
        let start = entry & !1;
        let first_literal = (start + 13) & !3;
        let second_literal = first_literal + 4;
        let imm = |insn: u64, literal: u64| ((literal - ((insn + 4) & !3)) / 4) as u8;
        let mut bytes = vec![0; usize::try_from(second_literal + 4 - start).unwrap()];
        bytes[..10].copy_from_slice(&[
            imm(start, first_literal),
            0x48,
            0x80,
            0xf3,
            0x08,
            0x88,
            imm(start + 6, second_literal),
            0x48,
            0x00,
            0x47,
        ]);
        let stack_offset = usize::try_from(first_literal - start).unwrap();
        bytes[stack_offset..stack_offset + 4].copy_from_slice(&(STACK as u32).to_le_bytes());
        bytes[stack_offset + 4..stack_offset + 8]
            .copy_from_slice(&((HALT as u32) | 1).to_le_bytes());
        bytes
    }
    #[test]
    fn validates_both_stack_and_halt_for_either_alignment() {
        for entry in [0x0801_53e0, 0x0801_53e2] {
            let bytes = stub(entry);
            assert!(check_hardfault_entry(&bytes, entry, entry | 1, STACK, HALT).is_ok());
            assert!(check_hardfault_entry(&bytes, entry, entry, STACK + 4, HALT).is_err());
            assert!(check_hardfault_entry(&bytes, entry, entry, STACK, HALT + 4).is_err());
            assert!(check_hardfault_entry(&bytes[..8], entry, entry, STACK, HALT).is_err());
            let mut bad = bytes.clone();
            bad[..2].copy_from_slice(&[0, 0xb5]);
            assert!(check_hardfault_entry(&bad, entry, entry, STACK, HALT).is_err());
            bad = bytes.clone();
            bad[8] = 1;
            assert!(check_hardfault_entry(&bad, entry, entry, STACK, HALT).is_err());
            bad = bytes.clone();
            let last_literal = bad.len() - 4;
            bad[last_literal] ^= 4;
            assert!(check_hardfault_entry(&bad, entry, entry, STACK, HALT).is_err());
            bad = bytes.clone();
            bad[last_literal] &= !1;
            assert!(check_hardfault_entry(&bad, entry, entry, STACK, HALT).is_err());
        }
    }
}
