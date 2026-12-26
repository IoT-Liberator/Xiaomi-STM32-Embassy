//! Check register order at the start of the packed application, before RAM
//! initialization and before the executor can accept interrupts.
use super::*;

const RESETS: [u32; 5] = [0x10, 0x14, 0x18, 0x20, 0x24];
const ENABLES: [(u32, u32); 5] = [
    (0x30, 0),
    (0x34, 0),
    (0x38, 0),
    (0x40, 0x400),
    (0x44, 0x8000),
];
const ICPR: u32 = 0xe000_e280;
const ISER: u32 = 0xe000_e100;
const IWDG: u32 = 0x4000_3000;

fn has_irqs(m: &Machine) -> bool {
    (0..4).any(|n| m.reg(ISER + 4 * n) != 0)
}

fn startup(slot: &[u8]) -> Machine {
    let m = from_loader(slot);
    assert!(has_irqs(&m));
    assert_ne!(m.reg(SYSTICK) & 7, 0);
    m
}

fn cleaned(_: &Machine, trace: &Trace) -> bool {
    let mut last_release = 0;
    for offset in RESETS {
        let Some(i) = trace.writes.iter().rposition(|&w| w == (RCC + offset, 0)) else {
            return false;
        };
        last_release = last_release.max(i);
    }
    let final_writes = &trace.writes[last_release + 1..];
    (0..4).all(|n| final_writes.contains(&(ICPR + 4 * n, u32::MAX)))
}

fn check_common(m: &Machine, trace: &Trace) {
    let writes = &trace.writes;
    assert!(!writes.is_empty() && !trace.unmasked);
    assert!(m.changes.operations.is_empty());
    assert_eq!(m.reg(VTOR), VECTOR);
    assert!(!writes.iter().any(|&(a, _)| a == VTOR));
    let watchdog: Vec<_> = writes
        .iter()
        .filter(|(a, _)| (IWDG..IWDG + 0x400).contains(a))
        .map(|(a, v)| (a - IWDG, *v))
        .collect();
    assert!(
        watchdog.is_empty()
            || watchdog == [(0, 0x5555), (4, 3), (8, 3000), (0, 0xcccc), (0, 0xaaaa)]
    );
    for offset in [0x70, 0x74] {
        assert!(!writes.iter().any(|&(a, _)| a == RCC + offset));
    }
    assert!(!writes
        .iter()
        .any(|&(a, _)| (FLASH + 4..=FLASH + 0x14).contains(&a)));
    assert!(!has_irqs(m));
    assert_eq!(m.reg(SYSTICK) & 7, 0);
    for offset in RESETS {
        assert!(writes.contains(&(RCC + offset, u32::MAX)));
        assert_eq!(m.reg(RCC + offset), 0);
    }
    for (offset, expected) in ENABLES {
        assert_eq!(m.reg(RCC + offset), expected, "RCC offset {offset:#x}");
    }
    assert!(writes.contains(&(RCC + 0xc, 0x00bf_0000)));
    assert!(cleaned(m, trace));
}

/// Stop as soon as the first non-stack RAM write proves that the loader’s
/// peripheral state has been cleared and the application can initialize RAM.
pub(super) fn ready(slot: &[u8]) -> Machine {
    let mut m = startup(slot);
    let mut trace = Trace::new(&m, word(slot, 0x200));
    trace.until(&mut m, 20_000, cleaned);
    assert!(masked(&m) && !trace.outside_stack);
    trace.until(&mut m, 2_000, |_, trace| trace.outside_stack);
    trace.finish(&m);
    check_common(&m, &trace);
    assert_eq!(m.reg(RCC + 8), 0);
    assert_eq!(
        m.reg(RCC) & (1 | (1 << 26) | (1 << 24) | (1 << 19) | (1 << 18) | (1 << 16)),
        1
    );
    assert_eq!(m.reg(RCC + 4), 0x2400_3010);
    assert_eq!(
        trace
            .writes
            .iter()
            .filter(|r| r.0 == FLASH)
            .map(|w| w.1)
            .collect::<Vec<_>>(),
        [0]
    );
    m
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn first_instruction_masks_interrupts() {
    let slot = packed();
    let mut m = startup(&slot);
    assert!(!masked(&m));
    let mut trace = Trace::new(&m, word(&slot, 0x200));
    trace.step(&mut m);
    trace.finish(&m);
    assert!(masked(&m));
    assert!(trace.writes.is_empty());
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn clears_peripherals_before_initializing_ram() {
    ready(&packed());
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn failed_clock_switch_prevents_ram_initialization() {
    let slot = packed();
    let mut m = startup(&slot);
    super::super::observation::hold_pll_status(&m);
    let mut trace = Trace::new(&m, word(&slot, 0x200));
    let mut pcs = [0; 1000];
    for i in 0..40_000 {
        pcs[i % 1000] = m.pc();
        trace.step(&mut m);
    }
    trace.finish(&m);
    assert!(masked(&m) && !trace.outside_stack);
    check_common(&m, &trace);
    assert!(trace
        .writes
        .iter()
        .any(|&(a, v)| a == AIRCR && v & 0xffff_0004 == RESET_REQUEST));
    assert!(pcs.iter().max().unwrap() - pcs.iter().min().unwrap() < 16);
    assert_ne!(m.reg(RCC) & (1 << 24), 0);
    assert_ne!(m.reg(RCC + 4), 0x2400_3010);
    assert!(trace.writes.iter().all(|w| w.0 != FLASH));
}
