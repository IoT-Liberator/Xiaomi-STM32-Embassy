//! Synthetic handoff and independent ARMv6-M boot expectations.
//! Only the peer supplies vectors. No loader bytes are in the probe ELF.

use super::{
    machine::{Machine, Route, STACK_TOP},
    request, ALL,
};
use cortexsim_core::{
    cpu::Memory,
    f0::rcc::{CSR_IWDGRSTF, CSR_PINRSTF, CSR_PORRSTF},
    mcu::{Mcu, Stop},
};
use cortexsim_purifier::elf::Elf;

pub(super) const FLASH: u32 = 0x0800_0000;
const APPLICATION: u32 = 0x0800_2000;
const SRAM: u32 = 0x2000_0000;
const LOADER: u32 = FLASH + 0xc0;
const LOADER_TRAP: u32 = FLASH + 0xd0;
const HANG: u32 = FLASH + 0xd2;
const UDF: u32 = FLASH + 0xd6;
const STARTS: u32 = SRAM + 0xc4;
const CAUSE: u32 = SRAM + 0xc8;
const EXCEPTION: u32 = SRAM + 0xcc;
const PREVIOUS_EXCEPTION: u32 = SRAM + 0xd0;
const PREVIOUS_STATUS: u32 = SRAM + 0xd4;

fn vectors(m: &mut Mcu, at: u32, sp: u32, reset: u32, trap: u32) {
    let mut table = [trap | 1; 16 + 32];
    table[0] = sp;
    table[1] = reset | 1;
    let bytes: Vec<_> = table.into_iter().flat_map(u32::to_le_bytes).collect();
    m.load(&bytes, at);
}

pub(super) fn install(m: &mut Mcu, elf: &Elf) {
    for segment in &elf.segments {
        assert!(segment.paddr >= APPLICATION + 256);
        assert!(u64::from(segment.paddr) + segment.data.len() as u64 <= u64::from(FLASH) + 65536);
        m.load(&segment.data, segment.paddr);
    }
    let trap = elf
        .symbols
        .iter()
        .find(|(_, _, name)| name == "exception")
        .expect("probe trap")
        .0;
    vectors(m, APPLICATION, STACK_TOP, elf.entry, trap);
    vectors(m, FLASH, STACK_TOP - 256, LOADER, LOADER_TRAP);

    // Hand off using the application's own MSP and Thumb entry. Use a
    // different loader MSP so an omitted stack switch is observable.
    let thumb: [u16; 6] = [
        0xb672, // cpsid i
        0x4802, // ldr r0, [pc, #8]  (APPLICATION literal)
        0x6801, // ldr r1, [r0]
        0x468d, // mov sp, r1
        0x6840, // ldr r0, [r0, #4]
        0x4700, // bx r0
    ];
    let code: Vec<_> = thumb.into_iter().flat_map(u16::to_le_bytes).collect();
    m.load(&code, LOADER);
    m.load(&APPLICATION.to_le_bytes(), LOADER + 12);
    m.load(&0xe7fe_u16.to_le_bytes(), LOADER_TRAP); // b .
    m.load(&[0x30, 0xbf, 0xfd, 0xe7], HANG); // wfi; b back to wfi
    m.load(&0xde00_u16.to_le_bytes(), UDF);
}

fn run(machine: &mut Machine, cycles: u64) -> Stop {
    let m = &mut machine.mcu;
    let result = m.run_until(m.now() + cycles, &mut |_, _| Ok(None));
    let errors = m.sys.strict.errors.borrow();
    assert!(errors.is_empty(), "strict errors: {errors:x?}");
    result
}

fn assert_boot(machine: &Machine, starts: u32, cause: u32) {
    let m = &machine.mcu;
    assert_eq!(m.cpu.regs.primask, 0);
    for offset in (0..48 * 4).step_by(4) {
        assert_eq!(
            m.mem.read32(SRAM + offset),
            m.mem.read32(APPLICATION + offset),
            "RAM vector at {offset:#x}"
        );
    }
    assert_eq!(m.mem.read32(STARTS), starts);
    assert_eq!(m.mem.read32(CAUSE) & 0xfe00_0000, cause);
    assert_eq!(m.mem.read32(EXCEPTION), 0);
    assert_eq!(m.sys.p.read(&m.sys, 0x4002_1024, 4) & 0xfe00_0000, 0);
    assert_eq!(machine.output(4), 0);
    assert_eq!(machine.output(12), 0);
}

#[test]
fn reset_rebuilds_all_vectors_and_discards_partial_observations() {
    for board in ALL {
        let mut machine = Machine::new(board.selector, board.route);
        assert_eq!(run(&mut machine, 6), Stop::Reached);
        let m = &mut machine.mcu;
        assert_eq!(m.cpu.regs.primask, 1);
        assert_eq!(m.cpu.sp(), STACK_TOP);
        assert_eq!(m.cpu.regs.r[15] | 1, m.mem.read32(APPLICATION + 4));
        board.startup(&mut machine);
        assert_boot(&machine, 1, CSR_PORRSTF | CSR_PINRSTF);
        machine.mcu.mem.write32(SRAM + 47 * 4, 0);
        machine.write_input(4, 900);
        machine.write_input(12, 1);
        machine.reset();
        board.startup(&mut machine);
        assert_boot(&machine, 2, CSR_PINRSTF);
        assert_eq!(machine.mcu.mem.read32(PREVIOUS_STATUS), 1);
    }
}

#[test]
fn an_early_fault_uses_the_loader_table_before_remap() {
    // Replace the first probe instruction in this MCU's private flash.
    // The loader trap spins, so a completed cycle budget alone is insufficient.
    let mut machine = Machine::new(1, Route::Pa9Pa10);
    let entry = machine.mcu.mem.read32(APPLICATION + 4) & !1;
    machine.mcu.load(&0xde00_u16.to_le_bytes(), entry);
    assert_eq!(run(&mut machine, 200), Stop::Reached);
    assert_eq!(machine.mcu.cpu.ipsr, 3);
    assert_eq!(machine.mcu.cpu.regs.r[15] & !1, LOADER_TRAP);
    assert_eq!(machine.output(8), 0);
}

#[test]
fn the_watchdog_restarts_a_stalled_session_without_replaying_power() {
    for board in ALL {
        let mut m = board.boot();
        let p = board.dialect;
        request(&mut m, p.turn_on, p.accepted);
        request(&mut m, p.read, p.on);
        m.mcu.cpu.regs.r[15] = HANG | 1;
        watchdog(&mut m, 0);
        board.startup(&mut m);
        assert_boot(&m, 2, CSR_PINRSTF | CSR_IWDGRSTF);
        assert_eq!(m.mcu.mem.read32(PREVIOUS_EXCEPTION), 0);
        request(&mut m, p.read, p.off);
    }
}

fn watchdog(machine: &mut Machine, expected_exception: u32) {
    assert_eq!(run(machine, 200), Stop::Reached);
    assert_eq!(machine.mcu.cpu.ipsr, expected_exception);
    assert_eq!(machine.mcu.mem.read32(EXCEPTION), expected_exception);
    // Last loop refresh was within one millisecond. Validate the timeout
    // against the modeled LSI, independently of the mailbox clock.
    let start = machine.mcu.ns();
    assert_eq!(run(machine, 48_000 * 129), Stop::ResetRequest("IWDG"));
    let elapsed = machine.mcu.ns() - start;
    assert!(
        (127_000_000..=128_000_000).contains(&elapsed),
        "IWDG after {elapsed} ns"
    );
    machine.restart(CSR_IWDGRSTF);
}

#[test]
fn a_hardfault_and_the_last_external_irq_trap_in_the_application() {
    for board in ALL {
        let mut m = board.boot();
        m.mcu.cpu.regs.r[15] = UDF | 1;
        watchdog(&mut m, 3);
        board.startup(&mut m);
        assert_boot(&m, 2, CSR_PINRSTF | CSR_IWDGRSTF);
        assert_eq!(m.mcu.mem.read32(PREVIOUS_EXCEPTION), 3);

        let sys = m.mcu.sys.clone();
        sys.p.write(&sys, 0xe000_e100, 4, 1 << 31); // NVIC_ISER
        sys.p.write(&sys, 0xe000_e200, 4, 1 << 31); // NVIC_ISPR
        watchdog(&mut m, 47);
        board.startup(&mut m);
        assert_boot(&m, 3, CSR_PINRSTF | CSR_IWDGRSTF);
        assert_eq!(m.mcu.mem.read32(PREVIOUS_EXCEPTION), 47);
    }
}

#[test]
fn an_unknown_selector_panics_without_configuring_outputs_and_can_recover() {
    let board = super::CA4;
    let mut m = Machine::new(u32::MAX, board.route);
    // This startup never reached the clock switch. The watchdog still
    // runs from LSI while the core spins in the panic handler at 8 MHz.
    assert_eq!(run(&mut m, 8_000), Stop::Reached);
    assert_eq!(m.output(8), 0xdead);
    let sys = &m.mcu.sys;
    assert_eq!(sys.p.read(sys, 0x4002_1014, 4), 0x14); // SRAM and flash only
    assert_eq!(sys.p.read(sys, 0x4002_1018, 4), 1); // SYSCFG only
    assert_eq!(sys.p.read(sys, 0x4002_101c, 4), 0);
    assert_eq!(run(&mut m, 8_000 * 129), Stop::ResetRequest("IWDG"));
    m.write_input(0, board.selector);
    m.restart(CSR_IWDGRSTF);
    board.startup(&mut m);
    assert_boot(&m, 2, CSR_PINRSTF | CSR_IWDGRSTF);
    assert_eq!(m.mcu.mem.read32(PREVIOUS_STATUS), 0xdead);
    request(&mut m, board.dialect.read, board.dialect.off);
}

#[test]
fn a_power_on_or_bad_signature_discards_old_reset_notes() {
    let board = super::ZA5;
    let mut m = board.boot();
    for cause in [CSR_PORRSTF, CSR_PINRSTF] {
        m.mcu.mem.write32(EXCEPTION, 3);
        if cause == CSR_PINRSTF {
            m.mcu.mem.write32(SRAM + 0xc0, 0);
        }
        m.restart(cause);
        board.startup(&mut m);
        assert_boot(&m, 1, cause | CSR_PINRSTF);
        assert_eq!(m.mcu.mem.read32(PREVIOUS_EXCEPTION), 0);
        assert_eq!(m.mcu.mem.read32(PREVIOUS_STATUS), 0);
    }
}

#[test]
fn the_idle_loop_services_the_watchdog_even_when_the_radio_clock_is_frozen() {
    for board in [super::CA4, super::ZA3, super::ZA5] {
        let mut m = board.boot();
        assert_eq!(run(&mut m, 48_000 * 130), Stop::Reached);
        assert_boot(&m, 1, CSR_PINRSTF | CSR_PORRSTF);
        request(&mut m, board.dialect.read, board.dialect.off);
    }
}

#[test]
fn elapsed_radio_time_crosses_a_tick_wrap_without_restarting() {
    for board in ALL {
        let mut m = board.boot();
        m.exchange(b"ok\r", b"");
        m.advance(u32::MAX - 99, super::POLL);
        m.exchange(b"down none\r", b"");
        m.advance(199, b"");
        m.advance(1, super::POLL);
        assert_eq!(m.output(4), 100);
        assert_eq!(m.mcu.mem.read32(STARTS), 1);
    }
}

#[test]
fn an_invalid_thumb_entry_faults_before_the_probe_can_start() {
    // Drop the Thumb bit in the synthetic application vector. Exercise
    // the actual BX in the handoff, without directly changing CPU state.
    let mut m = Machine::new(1, Route::Pa9Pa10);
    let entry = m.mcu.mem.read32(APPLICATION + 4) & !1;
    m.mcu.load(&entry.to_le_bytes(), APPLICATION + 4);
    assert_eq!(run(&mut m, 200), Stop::Reached);
    assert_eq!(m.mcu.cpu.ipsr, 3);
    assert_eq!(m.mcu.cpu.regs.r[15] & !1, LOADER_TRAP);
    assert_eq!(m.mcu.mem.read32(STARTS), 0);
    assert_eq!(m.output(8), 0);
}

#[test]
fn watchdog_discards_an_in_flight_power_command() {
    for board in ALL {
        let mut m = board.boot();
        let p = board.dialect;
        m.exchange(b"ok\r", b"");
        m.advance(200, super::POLL);
        m.exchange(p.turn_on.strip_suffix(b"\r").unwrap(), b"");
        // The parser holds the entire SET. Stall while its terminating
        // carriage return is still crossing the simulated USART.
        m.receive(b"\r");
        let sys = &m.mcu.sys;
        assert_ne!(
            sys.p.read(sys, 0x4001_381c, 4) & (1 << 16),
            0,
            "USART1 idle"
        );
        m.mcu.cpu.regs.r[15] = HANG | 1;
        watchdog(&mut m, 0);
        board.startup(&mut m);
        assert_boot(&m, 2, CSR_PINRSTF | CSR_IWDGRSTF);
        m.exchange(b"ok\r", b"");
        m.advance(200, super::POLL);
        m.exchange(b"\r", b""); // no old SET to complete
        m.exchange(p.read, p.off);
    }
}

#[test]
#[should_panic(expected = "stack guard at 0x200001fc")]
fn an_otherwise_healthy_exchange_detects_a_corrupted_stack_guard() {
    let mut m = super::CA4.boot();
    m.mcu.mem.write32(0x2000_01fc, 0);
    m.exchange(b"ok\r", b"");
}
