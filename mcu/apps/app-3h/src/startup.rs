//! First instructions after the stock bootloader's hand-off (HANDOFF.md).
//!
//! The bootloader selects the vector table at the start of the slot image and calls its reset
//! entry with interrupts enabled, four interrupt lines enabled and its own stack. A request on
//! one of those lines can therefore arrive before any instruction of ours has run. For that
//! reason the slot's vector table is a start-up-only table:
//!
//! * its reset entry masks interrupts with its first instruction;
//! * a left-over request masks interrupts and resumes; a fault requests a system reset;
//! * `main` selects the run-time table (the `cortex-m-rt` one, right behind this one) only
//!   after RAM is initialised, and unmasks interrupts once every driver exists and every
//!   interrupt line has its priority.
//!
//! No run-time handler can run before RAM is initialised, whenever a request arrives.
//!
//! Boot recovery (docs/BOOT_ATTEMPT.md): the boot-attempt stage goes at the top of
//! `__early_reset`, before the stack pointer is replaced; returning to the loader needs its
//! stack, registers and link register intact, and until `__pre_init` they are.

// The table. `.early_vectors` is placed at the start of the slot image by `memory.x`; the
// run-time `.vector_table` follows one 512-byte alignment unit later. Entry numbers are
// exception numbers; all 97 external lines of the F412 are present so that the table has the
// same shape as the run-time one.
core::arch::global_asm!(
    ".section .early_vectors,\"a\",%progbits",
    ".p2align 2",
    ".global __early_vector_table",
    ".type __early_vector_table,%object",
    "__early_vector_table:",
    ".word _stack_start", //  0  initial stack pointer (the stock loader does not load it)
    ".word __early_reset", //  1  reset entry, called by the loader
    ".word __early_fault", //  2  NMI
    ".word __early_fault", //  3  HardFault
    ".word __early_fault", //  4  MemManage
    ".word __early_fault", //  5  BusFault
    ".word __early_fault", //  6  UsageFault
    ".word 0, 0, 0, 0",   //  7-10 reserved
    ".word __early_mask", // 11  SVCall
    ".word __early_mask", // 12  DebugMonitor
    ".word 0",            // 13  reserved
    ".word __early_mask", // 14  PendSV
    ".word __early_mask", // 15  SysTick (still counting at the hand-off, interrupt off)
    ".rept 97",
    ".word __early_mask", // 16.. external interrupt lines 0-96
    ".endr",
    ".size __early_vector_table, . - __early_vector_table",
);

core::arch::global_asm!(
    ".section .text.__early,\"ax\",%progbits",
    // Reset entry. Interrupts are masked before anything else; the runtime's reset code
    // then starts with `bl __pre_init` (cortex-m-rt is built without `set-sp`/`set-vtor`).
    ".global __early_reset",
    ".type __early_reset,%function",
    ".thumb_func",
    "__early_reset:",
    "cpsid i",
    // Check signature and the complemented count before using the record.
    "ldr r0, ={record}",
    "ldr r1, [r0]",
    "lsrs r2, r1, #16",
    "ldr r3, ={signature}",
    "lsrs r3, r3, #16",
    "cmp r2, r3",
    "bne 2f",
    "uxtb r2, r1",
    "lsrs r3, r1, #8",
    "uxtb r3, r3",
    "mvns r2, r2",
    "uxtb r2, r2",
    "cmp r2, r3",
    "bne 2f",
    ".if {check_limit}",
    "cmp r3, #{limit}",
    "bhi 2f",
    "beq 3f",
    // Encode the next count, using a single record store even across reset.
    "adds r3, #1",
    "lsls r2, r3, #8",
    "mvns r3, r3",
    "uxtb r3, r3",
    "orrs r2, r3",
    "ldr r1, ={signature}",
    "orrs r1, r2",
    "b 4f",
    ".endif",
    "2:",
    "ldr r1, ={fresh}",
    "4:",
    "str r1, [r0]",
    "b.w Reset",
    // Reset the count and restore the loader's vector and SysTick interrupt state.
    "3:",
    "ldr r1, ={zero}",
    "str r1, [r0]",
    "ldr r0, =0xE000ED08",
    "ldr r1, ={loader}",
    "str r1, [r0]",
    "ldr r0, =0xE000E010",
    "ldr r1, [r0]",
    "orr r1, r1, #2",
    "str r1, [r0]",
    "cpsie i",
    "bx lr",
    ".size __early_reset, . - __early_reset",
    ".ltorg",
    // This is before the healthy mark; no driver exists and nothing is driven. The
    // reset stage normally counted the start. A fault before it ran can reset forever
    // without advancing the count, but never drives anything, no worse than parking.
    ".global __early_fault",
    ".type __early_fault,%function",
    ".thumb_func",
    "__early_fault:",
    "cpsid i",
    "ldr r0, =0xE000ED0C",
    "ldr r1, =0x05FA0004",
    "str r1, [r0]",
    "1:",
    "b 1b",
    ".size __early_fault, . - __early_fault",
    ".ltorg",
    record = const board_3h::boot_attempt::RECORD_ADDR,
    limit = const board_3h::boot_attempt::LIMIT,
    signature = const board_3h::boot_attempt::MAGIC << 16,
    fresh = const board_3h::boot_attempt::encode(1),
    zero = const board_3h::boot_attempt::encode(0),
    loader = const board_3h::flash_map::BOOTLOADER.start,
    check_limit = const !cfg!(feature = "mutant-boot-attempt-never-returns") as u8,
);

// A left-over request arrived before the reset entry could mask interrupts. Its source cannot
// be serviced here, so the handler does what the reset entry is about to do anyway: it masks
// interrupts and resumes. PRIMASK is not part of the exception frame, so it stays set after
// the return and the request cannot be taken again; it stays pending until the clean-up
// disables and clears every line.
#[cfg(not(feature = "mutant-early-irq-not-silenced"))]
core::arch::global_asm!(
    ".section .text.__early,\"ax\",%progbits",
    ".global __early_mask",
    ".type __early_mask,%function",
    ".thumb_func",
    "__early_mask:",
    "cpsid i",
    "bx lr",
    ".size __early_mask, . - __early_mask",
);
// Simulation mutant: the handler returns without masking, so a request whose source is still
// asserted is taken again at once and for ever.
#[cfg(feature = "mutant-early-irq-not-silenced")]
core::arch::global_asm!(
    ".section .text.__early,\"ax\",%progbits",
    ".global __early_mask",
    ".type __early_mask,%function",
    ".thumb_func",
    "__early_mask:",
    "bx lr",
    ".size __early_mask, . - __early_mask",
);

// `__pre_init` is called by the runtime's reset code as its first instruction, before RAM is
// initialised and with interrupts masked since `__early_reset`. It replaces the loader's stack
// pointer (the loader does not load ours, STOCK_BOOTLOADER.md §4.3) and tail-calls the
// clean-up, which touches registers and its own stack only and returns with interrupts still
// masked. If the clean-up cannot put the core on HSI the clock is unknown and the firmware
// does not start (S7): every peripheral is in reset, so nothing is driven, and the core resets.
// The attempt counted by `__early_reset` is kept, so repeated failures reach the loader window
// (BOOT_ATTEMPT.md).
core::arch::global_asm!(
    ".section .text.__pre_init,\"ax\",%progbits",
    ".global __pre_init",
    ".type __pre_init,%function",
    ".thumb_func",
    "__pre_init:",
    "ldr r0, =_stack_start",
    "msr msp, r0",
    "b {sanitize}",
    ".size __pre_init, . - __pre_init",
    ".ltorg",
    sanitize = sym handoff_sanitize,
);

extern "C" fn handoff_sanitize() {
    // SAFETY: reached only from `__pre_init`: once per reset, thread mode, interrupts
    // masked, before RAM and drivers are initialised.
    #[cfg(not(feature = "mutant-handoff-not-cleaned"))]
    if !unsafe { board_3h::handoff::sanitize() } {
        cortex_m::peripheral::SCB::sys_reset();
    }
}
