//! Static check of the 3H's run-time vector table and of the way into its fault stop: every
//! interrupt has a handler that was looked at, and HardFault loads a good stack first.
//! `cargo xtask faults --board mb3` runs it on the release ELF, together with `startup`.
use anyhow::{Context, Result, bail};
use object::{Object, ObjectSection, ObjectSymbol};

// The vector table of the 3H's chip: stm32-metapac 21.0.0 chips/stm32f412re/pac.rs defines 97
// external vectors. The other boards are checked in product.rs.
pub const VECTORS: usize = 16 + 97;
const RESERVED_IRQS: &[u16] = &[
    48, 52, 53, 74, 75, 76, 77, 78, 79, 82, 83, 86, 87, 88, 89, 90, 91, 93, 94,
];

// Add an IRQ only after checking that its handler cannot hang.
const BOUND_IRQS: &[(u16, &str)] = &[
    (6, "EXTI0"),
    (10, "EXTI4"),
    // Touch key IRQ on PC7: acknowledges the touch line and wakes the waiting task.
    (23, "EXTI9_5"),
    (28, "TIM2"),
    // Supervisor tick and deadline: returns after a flag read, or enters the fault stop on purpose.
    (30, "TIM4"),
    (37, "USART1"),
    // Buzzer PWM: acknowledge one period and advance at most one note. TIM13 is PWM only.
    (44, "TIM8_UP_TIM13"),
    // Forwards the supervisor tick below the critical-section mask (no SDIO on this board): one signal, returns.
    (49, "SDIO"),
    // PM sensor: same bounded buffered interrupt handler as USART1.
    (71, "USART6"),
    // Hosts the motor interrupt executor (no SPI4 on this board); same body the TIM4 vector had.
    (84, "SPI4"),
];

// STM32F412 PAC vector numbers. Any selected OLED DMA stream uses the
// same bounded handler (acknowledge the event and wake its waiting task).
const DMA_IRQS: &[(&str, u16)] = &[
    ("DMA1_STREAM0", 11),
    ("DMA1_STREAM1", 12),
    ("DMA1_STREAM2", 13),
    ("DMA1_STREAM3", 14),
    ("DMA1_STREAM4", 15),
    ("DMA1_STREAM5", 16),
    ("DMA1_STREAM6", 17),
    ("DMA1_STREAM7", 47),
    ("DMA2_STREAM0", 56),
    ("DMA2_STREAM1", 57),
    ("DMA2_STREAM2", 58),
    ("DMA2_STREAM3", 59),
    ("DMA2_STREAM4", 60),
    ("DMA2_STREAM5", 68),
    ("DMA2_STREAM6", 69),
    ("DMA2_STREAM7", 70),
];

fn expected_irqs(display: Option<&str>) -> Result<Vec<(u16, &str)>> {
    let mut bound = BOUND_IRQS.to_vec();
    if let Some(name) = display {
        let irq = DMA_IRQS
            .iter()
            .find_map(|&(handler, irq)| (handler == name).then_some(irq))
            .with_context(|| format!("unrecognized OLED DMA interrupt {name}"))?;
        bound.push((irq, name));
    }
    Ok(bound)
}

#[derive(Debug, PartialEq, Eq)]
struct VectorCounts {
    default: usize,
    bound: usize,
    zero: usize,
}

fn check_vectors(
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
    if vectors.len() != VECTORS {
        bail!(
            "vector table must contain {VECTORS} words, got {}",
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
        if RESERVED_IRQS.contains(&(irq as u16)) {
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

/// The HardFault vector and stack reset stub belong to the common application.
pub fn check_hardfault(elf: &object::File<'_>) -> Result<u64> {
    let hard = elf
        .symbol_by_name("HardFault")
        .context("missing HardFault")?;
    let hard_addr = hard.address();
    let section =
        elf.section_by_index(hard.section_index().context("HardFault has no section")?)?;
    check_hardfault_entry(
        section.data()?,
        section.address(),
        hard_addr,
        elf.symbol_by_name("_stack_start")
            .context("missing _stack_start")?
            .address(),
        elf.symbol_by_name("__fault_hard_fault_halt")
            .context("missing HardFault halt function")?
            .address(),
    )?;
    let table = elf
        .section_by_name(".vector_table")
        .context("missing vector table")?
        .data()?;
    let vector = u32::from_le_bytes(
        table
            .get(12..16)
            .context("missing HardFault vector")?
            .try_into()?,
    );
    if hard_addr == 0 || u64::from(vector) != (hard_addr | 1) {
        bail!("invalid HardFault vector");
    }
    Ok(hard_addr)
}

pub fn check(bytes: &[u8], display_dma_irq: Option<&str>) -> Result<()> {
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
    let hard_addr = check_hardfault(&elf)?;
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
    let bound: Vec<_> = expected_irqs(display_dma_irq)?
        .iter()
        .map(|&(irq, name)| (irq, name, symbol(name).map(|s| s.address())))
        .collect();
    let counts = check_vectors(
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
    fn test_vectors(display: Option<&'static str>) -> (Vec<u32>, TestBound) {
        let mut v = vec![0; VECTORS];
        for i in [2, 4, 5, 6, 11, 12, 14, 15] {
            v[i] = DEFAULT as u32 | 1;
        }
        v[1] = RESET as u32 | 1;
        v[3] = HARD as u32 | 1;
        for value in &mut v[16..] {
            *value = DEFAULT as u32 | 1;
        }
        for &irq in RESERVED_IRQS {
            v[16 + usize::from(irq)] = 0;
        }
        let bound: Vec<_> = expected_irqs(display)
            .unwrap()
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
        check_vectors(v, RESET, DEFAULT, HARD, b, [Some(0x500), Some(0x600)])
    }
    #[test]
    fn validates_core_and_external_allowlist() {
        let (v, b) = test_vectors(Some("DMA1_STREAM4"));
        assert_eq!(
            verify(&v, &b).unwrap(),
            VectorCounts {
                default: 67,
                bound: 11,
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
        assert!(check_vectors(&v, RESET, DEFAULT, HARD, &b, [Some(DEFAULT), None]).is_err());
        assert!(check_vectors(&v, RESET, DEFAULT, HARD, &b, [None, Some(HARD)]).is_err());
    }

    #[test]
    fn only_a_declared_display_binds_its_dma_vector() {
        let (mut absent, no_display) = test_vectors(None);
        assert_eq!(verify(&absent, &no_display).unwrap().bound, 10);
        let (present, display) = test_vectors(Some("DMA2_STREAM0"));
        assert_eq!(verify(&present, &display).unwrap().bound, 11);
        assert!(verify(&absent, &display).is_err());
        assert!(verify(&present, &no_display).is_err());
        absent[16 + 15] = 0x701;
        assert!(verify(&absent, &no_display).is_err());
        assert!(expected_irqs(Some("EXTI0")).is_err());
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
